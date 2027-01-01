//! One microphone owner across desktop windows. Only the owner and its fresh
//! session key can advance a turn. Closing consumes that key before doing IO.
use super::{run_blocking, AppState};
use deepagent_app_core::recording_service::PrivateRecording;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

pub(crate) type Sessions = Arc<Mutex<Option<Session<PrivateRecording>>>>;

pub(crate) struct Session<R> {
    owner: String,
    key: String,
    screen: bool,
    cancel: CancellationToken,
    phase: Phase<R>,
    recording_number: u64,
}

enum Phase<R> {
    Idle,
    Starting,
    Recording(R, tokio_util::sync::DropGuard),
    Transcribing,
    Ready(String),
    Running(String),
}

impl<R> Drop for Session<R> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn grant<R>(
    slot: &mut Option<Session<R>>,
    owner: &str,
    screen: bool,
    microphone: bool,
) -> Result<String, String> {
    if !microphone {
        return Err("Microphone permission required for dictation".into());
    }
    if slot.is_some() {
        return Err("Skydive is already active".into());
    }
    let key = deepagent_core::id::EventId::new().to_string();
    *slot = Some(Session {
        owner: owner.into(),
        key: key.clone(),
        screen,
        cancel: CancellationToken::new(),
        phase: Phase::Idle,
        recording_number: 0,
    });
    Ok(key)
}

fn current<'a, R>(
    slot: &'a mut Option<Session<R>>,
    owner: &str,
    key: &str,
) -> Result<&'a mut Session<R>, String> {
    slot.as_mut()
        .filter(|s| s.owner == owner && s.key == key)
        .ok_or_else(|| "Skydive session closed or belongs to another window".into())
}

impl<R> Session<R> {
    fn start(&mut self) -> Result<(), String> {
        if !matches!(self.phase, Phase::Idle | Phase::Ready(_)) {
            return Err("Skydive is busy".into());
        }
        self.phase = Phase::Starting;
        Ok(())
    }

    fn recording(&mut self, recorder: R) -> Result<(CancellationToken, u64), String> {
        if !matches!(self.phase, Phase::Starting) {
            return Err("Unexpected recording".into());
        }
        self.recording_number += 1;
        let timer = self.cancel.child_token();
        self.phase = Phase::Recording(recorder, timer.clone().drop_guard());
        Ok((timer, self.recording_number))
    }

    fn transcribe(&mut self) -> Result<R, String> {
        if !matches!(self.phase, Phase::Recording(..)) {
            return Err("No active recording".into());
        }
        let Phase::Recording(recorder, _timer) =
            std::mem::replace(&mut self.phase, Phase::Transcribing)
        else {
            unreachable!()
        };
        Ok(recorder)
    }

    fn transcript(&mut self, text: &str) -> Result<(), String> {
        if !matches!(self.phase, Phase::Transcribing) {
            return Err("Unexpected transcript".into());
        }
        self.phase = if text.is_empty() {
            Phase::Idle
        } else {
            Phase::Ready(format!("[DAS-Skydive] {text}"))
        };
        Ok(())
    }

    fn check(&self, prompt: &str) -> Result<bool, String> {
        if !matches!(&self.phase,Phase::Ready(text) if text==prompt) {
            return Err("Skydive requires a new transcript".into());
        }
        Ok(self.screen)
    }
}

#[tauri::command]
pub fn skydive_open(
    window: tauri::Webview,
    state: State<'_, AppState>,
    screen: bool,
    microphone: bool,
) -> Result<String, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    grant(
        &mut *state.skydive.lock().map_err(|e| e.to_string())?,
        window.label(),
        screen,
        microphone,
    )
}

#[tauri::command]
pub async fn skydive_voice_start(
    window: tauri::Webview,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    if !state.speech.engine_installed() || !state.speech.model_installed() {
        return Err("resources".into());
    }
    let sessions = state.skydive.clone();
    let owner = window.label().to_owned();
    let timer_key = key.clone();
    let (timer, number) = run_blocking(move || {
        let cancel = {
            let mut slot = sessions.lock().map_err(|e| e.to_string())?;
            let session = current(&mut slot, &owner, &key)?;
            session.start()?;
            session.cancel.clone()
        };
        let result = PrivateRecording::start(cancel);
        let mut slot = sessions.lock().map_err(|e| e.to_string())?;
        let session = current(&mut slot, &owner, &key)?;
        match result {
            Ok(recorder) => session.recording(recorder),
            Err(e) => {
                session.phase = Phase::Idle;
                Err(e.to_string())
            }
        }
    })
    .await?;
    // A lost renderer must not leave a live microphone indefinitely.
    let sessions = state.skydive.clone();
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            _ = timer.cancelled()=>return,
            _ = tokio::time::sleep(std::time::Duration::from_secs(120))=>{}
        }
        let expired = if let Ok(mut slot) = sessions.lock() {
            if slot.as_ref().is_some_and(|s| {
                s.key == timer_key
                    && s.recording_number == number
                    && matches!(s.phase, Phase::Recording(..))
            }) {
                slot.take()
            } else {
                None
            }
        } else {
            None
        };
        if expired.is_some() {
            drop(expired);
            let _ = window.emit_to(window.label(), "skydive://closed", timer_key);
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn skydive_voice_stop(
    window: tauri::Webview,
    state: State<'_, AppState>,
    key: String,
) -> Result<String, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let (recorder, cancel) = {
        let mut slot = state.skydive.lock().map_err(|e| e.to_string())?;
        let session = current(&mut slot, window.label(), &key)?;
        (session.transcribe()?, session.cancel.clone())
    };
    let result = match run_blocking(move || recorder.finish().map_err(|e| e.to_string())).await {
        Ok(wav) => state
            .speech
            .transcribe_private(wav, cancel)
            .await
            .map_err(|e| e.to_string()),
        Err(error) => Err(error),
    };
    let mut slot = state.skydive.lock().map_err(|e| e.to_string())?;
    current(&mut slot, window.label(), &key)?.transcript(result.as_deref().unwrap_or_default())?;
    result
}

fn take<R>(
    slot: &mut Option<Session<R>>,
    owner: Option<&str>,
    key: Option<&str>,
) -> Option<Session<R>> {
    if slot
        .as_ref()
        .is_some_and(|s| owner.is_none_or(|o| o == s.owner) && key.is_none_or(|k| k == s.key))
    {
        slot.take()
    } else {
        None
    }
}

fn stop(
    state: &AppState,
    owner: Option<&str>,
    key: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    let Some(session) = take(
        &mut *state.skydive.lock().map_err(|e| e.to_string())?,
        owner,
        key,
    ) else {
        return Ok(None);
    };
    session.cancel.cancel();
    if let Phase::Running(run) = &session.phase {
        if state
            .chat
            .request_cancel(run)
            .map_err(|e| e.to_string())?
            .accepted
        {
            state.run_events.bump();
        }
    }
    Ok(Some((session.owner.clone(), session.key.clone())))
}

#[tauri::command]
pub fn skydive_close(
    window: tauri::Webview,
    state: State<'_, AppState>,
    key: String,
) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    stop(&state, Some(window.label()), Some(&key)).map(|_| ())
}

pub fn stop_owner(app: &tauri::AppHandle, owner: Option<&str>) {
    if let Some(state) = app.try_state::<AppState>() {
        match stop(&state, owner, None) {
            Ok(Some((owner, key))) => {
                let _ = app.emit_to(owner, "skydive://closed", key);
            }
            Err(error) => eprintln!("[skydive] session cleanup failed: {error}"),
            _ => {}
        }
    }
}

pub struct Turn {
    sessions: Sessions,
    owner: String,
    key: String,
    run: String,
    admitted: bool,
}

impl Turn {
    pub fn new(sessions: Sessions, owner: &str, key: String, run: String) -> Self {
        Self {
            sessions,
            owner: owner.into(),
            key,
            run,
            admitted: false,
        }
    }

    pub fn needs_frame(&self, prompt: &str) -> Result<bool, String> {
        current(
            &mut *self.sessions.lock().map_err(|e| e.to_string())?,
            &self.owner,
            &self.key,
        )?
        .check(prompt)
    }

    /// No close can slip between the final permission check and admission.
    pub fn admit<T>(
        &mut self,
        prompt: &str,
        admission: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut slot = self.sessions.lock().map_err(|e| e.to_string())?;
        let session = current(&mut slot, &self.owner, &self.key)?;
        session.check(prompt)?;
        let result = admission()?;
        session.phase = Phase::Running(self.run.clone());
        self.admitted = true;
        Ok(result)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if !self.admitted {
            return;
        }
        if let Ok(mut slot) = self.sessions.lock() {
            if let Ok(session) = current(&mut slot, &self.owner, &self.key) {
                if matches!(&session.phase, Phase::Running(run) if run == &self.run) {
                    session.phase = Phase::Idle;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FakeMic(Arc<AtomicBool>);
    impl Drop for FakeMic {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn skydive_close_releases_only_owned_resources_and_revokes_grant() {
        let mut slot = None;
        assert!(grant(&mut slot, "main", true, false).is_err());
        let key = grant(&mut slot, "main", false, true).unwrap();
        assert!(grant(&mut slot, "other", true, true).is_err());
        let released = Arc::new(AtomicBool::new(false));
        let s = current(&mut slot, "main", &key).unwrap();
        assert!(!s.screen);
        assert!(s.transcribe().is_err());
        s.start().unwrap();
        let (timer, _) = s.recording(FakeMic(released.clone())).unwrap();
        assert!(s.start().is_err());
        assert!(take(&mut slot, Some("other"), Some(&key)).is_none());
        assert!(!released.load(Ordering::SeqCst));
        drop(take(&mut slot, Some("main"), Some(&key)));
        assert!(released.load(Ordering::SeqCst));
        assert!(timer.is_cancelled());
        let next = grant(&mut slot, "main", true, true).unwrap();
        assert_ne!(next, key);
        assert!(take(&mut slot, Some("main"), Some(&key)).is_none());
        assert!(current(&mut slot, "main", &next).is_ok());
    }

    #[test]
    fn skydive_transcription_cancel_and_one_shot_admission() {
        let mut slot = None;
        let key = grant(&mut slot, "main", false, true).unwrap();
        let s = current(&mut slot, "main", &key).unwrap();
        s.start().unwrap();
        let (timer, _) = s.recording(()).unwrap();
        s.transcribe().unwrap();
        assert!(timer.is_cancelled());
        assert!(s.start().is_err());
        let cancel = s.cancel.clone();
        drop(take(&mut slot, Some("main"), None));
        assert!(cancel.is_cancelled());
        assert!(current(&mut slot, "main", &key).is_err());
    }

    #[test]
    fn skydive_close_between_capture_and_admission_blocks_dispatch() {
        let sessions = Sessions::default();
        let key = grant(&mut *sessions.lock().unwrap(), "main", true, true).unwrap();
        sessions.lock().unwrap().as_mut().unwrap().phase = Phase::Ready("prompt".into());
        let mut turn = Turn::new(sessions.clone(), "main", key, "own-run".into());
        assert_eq!(turn.needs_frame("prompt"), Ok(true));
        assert!(turn.needs_frame("forged").is_err());
        drop(take(&mut *sessions.lock().unwrap(), Some("main"), None));
        assert!(turn
            .admit::<()>("prompt", || panic!("late admission"))
            .is_err());
    }

    #[test]
    fn skydive_run_ownership_is_one_shot_and_completion_does_not_cancel_chat() {
        let sessions = Sessions::default();
        let key = grant(&mut *sessions.lock().unwrap(), "main", false, true).unwrap();
        let mut turn = Turn::new(sessions.clone(), "main", key, "own-run".into());
        let prompt = "[DAS-Skydive] next";
        {
            let mut slot = sessions.lock().unwrap();
            let session = slot.as_mut().unwrap();
            session.phase = Phase::Transcribing;
            session.transcript("next").unwrap();
        }
        assert_eq!(turn.needs_frame(prompt), Ok(false));
        turn.admit(prompt, || Ok(())).unwrap();
        assert!(turn.admit::<()>(prompt, || panic!("replayed")).is_err());
        assert!(
            matches!(&sessions.lock().unwrap().as_ref().unwrap().phase,Phase::Running(run) if run=="own-run")
        );
        drop(turn);
        assert!(matches!(
            sessions.lock().unwrap().as_ref().unwrap().phase,
            Phase::Idle
        ));
    }
}
