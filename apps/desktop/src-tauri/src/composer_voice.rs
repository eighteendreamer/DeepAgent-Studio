//! Local, draft-only dictation. Never publish preview text on the meeting event bus.
use super::{run_blocking, AppState};
use deepagent_app_core::{
    recording_service::CpalRecorder, speech_service::LiveTranscriptionWorker, AudioRecorder,
    SpeechService, TranscriptSegmentDto,
};
use serde::Serialize;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicU16, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, Manager, State, WebviewWindow};
use tokio_util::sync::CancellationToken;

const LIMIT: Duration = Duration::from_secs(120);

#[derive(Default, Clone)]
pub(crate) struct VoiceInput(Arc<Mutex<Option<Owner>>>);
struct Owner {
    window: String,
    id: String,
    control: mpsc::Sender<bool>,
    cancel: CancellationToken,
    released: CancellationToken,
}

struct Lease {
    input: VoiceInput,
    control: mpsc::Receiver<bool>,
    cancel: CancellationToken,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.input.0.lock() {
            if let Some(owner) = slot.take() {
                owner.released.cancel();
            }
        }
    }
}

impl VoiceInput {
    pub(crate) fn cancel_window(&self, window: &str) {
        self.signal(window, None, true);
    }

    // The UI can start a new draft before the OS has released the previous
    // device. Only wait for our own cancelled capture, never steal another one.
    async fn wait_for_release(&self, window: &str) {
        let pending = self.0.lock().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|owner| owner.window == window && owner.cancel.is_cancelled())
                .map(|owner| owner.released.clone())
        });
        if let Some(released) = pending {
            let _ = tokio::time::timeout(Duration::from_secs(2), released.cancelled()).await;
        }
    }

    fn acquire(&self, window: &str, id: String) -> Result<Lease, String> {
        if !(window == "main" || window.starts_with("session-")) || id.is_empty() || id.len() > 64 {
            return Err("unavailable".into());
        }
        let mut slot = self.0.lock().map_err(|_| "unavailable")?;
        if slot.is_some() {
            return Err("busy".into());
        }
        let (tx, control) = mpsc::channel();
        let cancel = CancellationToken::new();
        *slot = Some(Owner {
            window: window.into(),
            id,
            control: tx,
            cancel: cancel.clone(),
            released: CancellationToken::new(),
        });
        Ok(Lease {
            input: self.clone(),
            control,
            cancel,
        })
    }

    fn signal(&self, window: &str, id: Option<&str>, discard: bool) {
        if let Ok(slot) = self.0.lock() {
            if let Some(owner) = slot
                .as_ref()
                .filter(|owner| owner.window == window && id.is_none_or(|id| id == owner.id))
            {
                if discard {
                    owner.cancel.cancel();
                }
                let _ = owner.control.send(discard);
            }
        }
    }
}

pub(crate) fn window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if matches!(
        event,
        tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
    ) {
        window.state::<VoiceInput>().cancel_window(window.label());
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Update {
    Listening,
    Level { peak: u16, seconds: u64 },
    Preview { text: String },
    Transcribing,
}

fn transcript(segments: Vec<TranscriptSegmentDto>) -> String {
    segments
        .into_iter()
        .map(|s| s.text)
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned()
}

// Keep the native deadline independent of webview throttling. A dedicated recorder
// prevents interference with the microphone listener used by meetings and hotkeys.
fn capture(
    recorder: &dyn AudioRecorder,
    path: &Path,
    lease: &Lease,
    peak: &AtomicU16,
    preview: mpsc::Receiver<String>,
    send: impl Fn(Update) -> bool,
    limit: Duration,
) -> Result<bool, String> {
    if lease.control.try_recv().is_ok() {
        return Ok(false);
    }
    recorder.start("composer", path).map_err(|_| "microphone")?;
    let start = Instant::now();
    let mut keep = send(Update::Listening);
    while keep && start.elapsed() < limit {
        match lease.control.recv_timeout(Duration::from_millis(70)) {
            Ok(discard) => {
                keep = !discard;
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                keep = false;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        keep = send(Update::Level {
            peak: peak.swap(0, Ordering::Relaxed),
            seconds: start.elapsed().as_secs(),
        });
        if let Ok(text) = preview.try_recv() {
            keep &= send(Update::Preview { text });
        }
    }
    recorder.stop("composer").map_err(|_| "microphone")?;
    Ok(keep && send(Update::Transcribing))
}

#[tauri::command]
pub(crate) async fn composer_voice_start(
    window: WebviewWindow,
    state: State<'_, AppState>,
    input: State<'_, VoiceInput>,
    id: String,
    updates: Channel<Update>,
) -> Result<String, String> {
    input.wait_for_release(window.label()).await;
    let lease = input.acquire(window.label(), id)?;
    let speech = state.speech.clone();
    run_blocking(move || dictate(lease, speech, updates)).await
}

fn dictate(
    lease: Lease,
    speech: Arc<SpeechService>,
    updates: Channel<Update>,
) -> Result<String, String> {
    if !speech.engine_installed() || !speech.model_installed() {
        return Err("resources".into());
    }
    let dir = tempfile::tempdir().map_err(|_| "unavailable")?;
    let path = dir.path().join("input.wav");
    let recorder = CpalRecorder::new();
    let peak = Arc::new(AtomicU16::new(0));
    let meter = peak.clone();
    let (tx, preview) = mpsc::channel();
    let preview_cancel = lease.cancel.child_token();
    let _preview_guard = preview_cancel.clone().drop_guard();
    let live = LiveTranscriptionWorker::for_draft(
        speech.clone(),
        preview_cancel.clone(),
        Arc::new(move |update| {
            let _ = tx.send(transcript(update.segments));
        }),
    );
    let listen = live.listener();
    recorder
        .set_chunk_listener(Some(Arc::new(move |id, samples, rate| {
            let high = samples.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
            meter.fetch_max(high, Ordering::Relaxed);
            listen(id, samples, rate);
        })))
        .map_err(|_| "microphone")?;
    let keep = capture(
        &recorder,
        &path,
        &lease,
        &peak,
        preview,
        |update| updates.send(update).is_ok(),
        LIMIT,
    )?;
    preview_cancel.cancel();
    drop(recorder);
    drop(live);
    if !keep || lease.cancel.is_cancelled() {
        return Ok(String::new());
    }
    // This entry point does not save a transcript or register a meeting.
    let result = tokio::runtime::Handle::current()
        .block_on(speech.transcribe_draft_wav(&path, &lease.cancel));
    if lease.cancel.is_cancelled() {
        return Ok(String::new());
    }
    let text = result.map(transcript).map_err(|error| {
        if error.to_string().contains("no transcript segments") {
            "empty"
        } else {
            "failed"
        }
    })?;
    if text.is_empty() {
        return Err("empty".into());
    }
    Ok(text)
}

#[tauri::command]
pub(crate) fn composer_voice_stop(
    window: WebviewWindow,
    input: State<'_, VoiceInput>,
    id: String,
    discard: bool,
) {
    input.signal(window.label(), Some(&id), discard);
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::error::Result as CoreResult;
    use std::sync::atomic::AtomicBool;

    #[derive(Default)]
    struct FakeMic(AtomicBool);
    impl AudioRecorder for FakeMic {
        fn list_input_devices(&self) -> CoreResult<Vec<String>> {
            Ok(vec![])
        }
        fn start(&self, _: &str, path: &Path) -> CoreResult<()> {
            std::fs::write(path, b"fixture").unwrap();
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn stop(&self, _: &str) -> CoreResult<()> {
            self.0.store(false, Ordering::Relaxed);
            Ok(())
        }
        fn pause(&self, _: &str) -> CoreResult<()> {
            unreachable!()
        }
        fn resume(&self, _: &str) -> CoreResult<()> {
            unreachable!()
        }
    }

    #[test]
    fn only_owner_may_end_its_current_capture() {
        let input = VoiceInput::default();
        assert!(input.acquire("pet", "a".into()).is_err());
        let lease = input.acquire("main", "a".into()).unwrap();
        assert!(input.acquire("session-b", "b".into()).is_err());
        input.signal("main", Some("stale"), false);
        input.signal("session-b", Some("a"), true);
        assert!(lease.control.try_recv().is_err());
        assert!(!lease.cancel.is_cancelled());
        input.signal("main", None, true);
        assert!(lease.control.recv().unwrap());
        assert!(lease.cancel.is_cancelled());
        drop(lease);
        assert!(input.acquire("session-b", "b".into()).is_ok());
    }

    #[tokio::test]
    async fn reload_cancels_preview_and_allows_immediate_retry() {
        let input = VoiceInput::default();
        let lease = input.acquire("main", "first".into()).unwrap();
        let preview = lease.cancel.child_token();
        input.signal("main", Some("first"), false);
        assert!(!lease.cancel.is_cancelled());
        input.cancel_window("main");
        assert!(preview.is_cancelled());
        let retry = async {
            input.wait_for_release("main").await;
            input.acquire("main", "second".into()).unwrap()
        };
        let (next, ()) = tokio::join!(retry, async {
            tokio::task::yield_now().await;
            drop(lease)
        });
        input.signal("main", Some("first"), true);
        assert!(!next.cancel.is_cancelled());
    }

    #[test]
    fn stop_cancel_deadline_and_lost_webview_release_the_stream() {
        for (discard, connected, limit, expected) in [
            (Some(true), true, LIMIT, false),
            (Some(false), true, LIMIT, true),
            (None, false, LIMIT, false),
            (None, true, Duration::ZERO, true),
        ] {
            let input = VoiceInput::default();
            let lease = input.acquire("main", "a".into()).unwrap();
            let mic = FakeMic::default();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("input.wav");
            let keep = capture(
                &mic,
                &path,
                &lease,
                &AtomicU16::new(0),
                mpsc::channel().1,
                |update| {
                    if let (Update::Listening, Some(discard)) = (update, discard) {
                        input.signal("main", Some("a"), discard);
                    }
                    connected
                },
                limit,
            )
            .unwrap();
            assert_eq!(keep, expected);
            assert!(!mic.0.load(Ordering::Relaxed));
            drop(dir);
            assert!(!path.exists());
        }
    }
}
