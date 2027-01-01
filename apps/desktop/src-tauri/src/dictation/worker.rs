use super::{input, model::*, Dictation};
use deepagent_app_core::{RecordingService, RecordingSessionDto, SpeechService};
use std::sync::{atomic::Ordering, mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_RECORDING: Duration = Duration::from_secs(120);

struct Capture {
    session: RecordingSessionDto,
    mode: Mode,
    target: usize,
    started: Instant,
    prompt: String,
}

pub(super) fn run(
    app: tauri::AppHandle,
    state: Arc<Dictation>,
    receiver: mpsc::Receiver<(u32, bool)>,
    recording: Arc<RecordingService>,
    speech: Arc<SpeechService>,
) {
    let mut capture: Option<Capture> = None;
    loop {
        let raw = receiver.recv_timeout(Duration::from_millis(200));
        let disconnected = matches!(raw, Err(mpsc::RecvTimeoutError::Disconnected));
        let event = raw
            .ok()
            .and_then(|(id, pressed)| resolve_event(&state, id, pressed));
        let expired = capture
            .as_ref()
            .is_some_and(|active| active.started.elapsed() >= MAX_RECORDING);
        let stop = expired
            || matches!((&capture, &event), (Some(active), Some((mode, pressed))) if should_stop(active.mode, *mode, *pressed));
        if stop {
            let id = &capture.as_ref().expect("stop requires capture").session.id;
            if let Err(error) = recording.stop_recording(id) {
                // Preserve ownership until a successful stop; never abandon a live microphone.
                state.set_status(
                    &app,
                    "recording",
                    Some(format!("停止录音失败，请再次结束听写：{error}")),
                );
                if let Some(active) = capture.as_mut() {
                    active.started = Instant::now();
                }
                continue;
            }
            let active = capture.take().expect("stop requires active capture");
            state.set_status(&app, "transcribing", None);
            let result = finish(&state, &recording, &speech, &active);
            // Drain presses received while busy; they must not start a surprise recording.
            while receiver.try_recv().is_ok() {}
            if let Ok(mut down) = state.down.lock() {
                down.clear();
            }
            state.busy.store(false, Ordering::Release);
            state.set_status(
                &app,
                if result.is_ok() { "idle" } else { "error" },
                result.err(),
            );
        } else if let Some((mode, true)) = event {
            if capture.is_some() {
                continue;
            }
            if !speech.engine_installed() || !speech.model_installed() {
                state.set_status(
                    &app,
                    "error",
                    Some("请先在「按需加载」安装 Sherpa-ONNX 语音引擎和 SenseVoiceSmall 模型。".into()),
                );
                continue;
            }
            state.busy.store(true, Ordering::Release);
            let target = input::target();
            let prompt = match state.settings.lock() {
                Ok(settings) => settings.dictionary.join("、"),
                Err(_) => {
                    state.busy.store(false, Ordering::Release);
                    continue;
                }
            };
            match recording.start_recording(&format!("dictation-{}", now())) {
                Ok(session) => {
                    capture = Some(Capture {
                        session,
                        mode,
                        target,
                        prompt,
                        started: Instant::now(),
                    });
                    state.set_status(&app, "recording", None);
                }
                Err(error) => {
                    state.busy.store(false, Ordering::Release);
                    state.set_status(&app, "error", Some(format!("无法启动麦克风：{error}")));
                }
            }
        } else if disconnected {
            break;
        }
    }
}

fn resolve_event(state: &Dictation, id: u32, pressed: bool) -> Option<(Mode, bool)> {
    let mut down = state.down.lock().ok()?;
    let changed = if pressed {
        down.insert(id)
    } else {
        down.remove(&id)
    };
    if !changed {
        return None;
    }
    drop(down);
    if state
        .capture_until
        .lock()
        .ok()?
        .is_some_and(|until| until > Instant::now())
    {
        return None;
    }
    let settings = state.settings.lock().ok()?;
    let matches = |key: &Option<String>| {
        key.as_deref()
            .and_then(|key| parse_shortcut(key).ok())
            .is_some_and(|key| key.id() == id)
    };
    let mode = if matches(&settings.hold) {
        Mode::Hold
    } else if matches(&settings.toggle) {
        Mode::Toggle
    } else {
        return None;
    };
    Some((mode, pressed))
}

fn finish(
    state: &Dictation,
    recording: &RecordingService,
    speech: &SpeechService,
    capture: &Capture,
) -> Result<(), String> {
    let path = capture
        .session
        .audio_path
        .as_deref()
        .ok_or("听写录音文件不存在")?;
    let result = (|| {
        let segments = speech
            .transcribe_file_with_prompt(&path, &capture.prompt)
            .map_err(|e| e.to_string())?;
        let text = segments
            .into_iter()
            .map(|segment| segment.text)
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_string();
        if text.is_empty() {
            return Err("未识别到语音，请重试。".into());
        }
        if text.chars().count() > 20_000 {
            return Err("听写结果过长，请分段听写。".into());
        }
        save_and_deliver(state, &capture.session.id, &text, |text| {
            input::insert(capture.target, text)
        })
    })();
    // Transient capture uses the existing recording/transcription service, but only
    // the bounded, explicitly clearable text history survives dictation.
    let audio = std::path::Path::new(&path);
    let transcript = audio.with_file_name(format!(
        "{}_转写.json",
        audio.file_stem().unwrap_or_default().to_string_lossy()
    ));
    for file in [audio, transcript.as_path()] {
        if let Err(error) = std::fs::remove_file(file) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[dictation] transient audio cleanup failed: {error}");
            }
        }
    }
    recording
        .forget_finished(&capture.session.id)
        .map_err(|e| e.to_string())?;
    result
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn save_and_deliver(
    state: &Dictation,
    id: &str,
    text: &str,
    insert: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    // Persist before injecting, so a rejected or partially delivered result is recoverable.
    {
        let mut history = state.history.lock().map_err(|e| e.to_string())?;
        let mut next = history.clone();
        next.insert(
            0,
            DictationRecord {
                id: id.to_string(),
                created_at: now(),
                text: text.to_string(),
                inserted: false,
            },
        );
        next.truncate(20);
        crate::desktop_preferences::write(&state.history_path, &next)?;
        *history = next;
    }
    insert(text)?;
    let mut history = state.history.lock().map_err(|e| e.to_string())?;
    if let Some(record) = history.iter_mut().find(|record| record.id == id) {
        record.inserted = true;
    }
    crate::desktop_preferences::write(&state.history_path, &*history)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        sync::{atomic::AtomicBool, Mutex},
    };

    #[test]
    fn denied_input_keeps_recoverable_text_and_history_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let (sender, _receiver) = mpsc::channel();
        let state = Dictation {
            settings: Mutex::new(DictationSettings::default()),
            history: Mutex::new(Vec::new()),
            status: Mutex::new(DictationStatus::default()),
            settings_path: dir.path().join("settings.json"),
            history_path: dir.path().join("history.json"),
            busy: AtomicBool::new(false),
            down: Mutex::new(HashSet::new()),
            registered: Mutex::new(Vec::new()),
            capture_until: Mutex::new(None),
            sender,
        };
        state.settings.lock().unwrap().hold = Some("mod+shift+d".into());
        let key = parse_shortcut("mod+shift+d").unwrap().id();
        assert!(matches!(
            resolve_event(&state, key, true),
            Some((Mode::Hold, true))
        ));
        assert!(
            resolve_event(&state, key, true).is_none(),
            "key-repeat is ignored"
        );
        assert!(matches!(
            resolve_event(&state, key, false),
            Some((Mode::Hold, false))
        ));
        *state.capture_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(30));
        assert!(
            resolve_event(&state, key, true).is_none(),
            "editing a binding never starts capture"
        );
        assert!(resolve_event(&state, key, false).is_none());
        *state.capture_until.lock().unwrap() = None;
        let result = save_and_deliver(&state, "denied", "中文😀", |text| {
            let history: Vec<DictationRecord> =
                crate::desktop_preferences::read(&state.history_path).unwrap();
            assert_eq!(history[0].text, text);
            Err("fixture changed foreground".into())
        });
        assert!(result.is_err());
        assert!(!state.history.lock().unwrap()[0].inserted);
        for i in 0..22 {
            save_and_deliver(&state, &i.to_string(), "记录", |_| Ok(())).unwrap();
        }
        let loaded: Vec<DictationRecord> =
            crate::desktop_preferences::read(&state.history_path).unwrap();
        assert_eq!(loaded.len(), 20);
        assert_eq!(loaded[0].id, "21");
        assert!(loaded[0].inserted);
    }
}
