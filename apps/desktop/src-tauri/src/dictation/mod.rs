mod input;
mod model;
mod worker;

use deepagent_app_core::{RecordingService, SpeechService};
use model::*;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub struct Dictation {
    settings: Mutex<DictationSettings>,
    history: Mutex<Vec<DictationRecord>>,
    status: Mutex<DictationStatus>,
    settings_path: PathBuf,
    history_path: PathBuf,
    busy: AtomicBool,
    down: Mutex<HashSet<u32>>,
    registered: Mutex<Vec<Shortcut>>,
    capture_until: Mutex<Option<std::time::Instant>>,
    sender: mpsc::Sender<(u32, bool)>,
}

impl Dictation {
    pub fn start(
        app: &tauri::AppHandle,
        root: &std::path::Path,
        recording: Arc<RecordingService>,
        speech: Arc<SpeechService>,
    ) -> Result<Arc<Self>, String> {
        let settings_path = root.join("dictation-settings.json");
        let history_path = root.join("dictation-history.json");
        let settings: DictationSettings = crate::desktop_preferences::read(&settings_path)?;
        let history = crate::desktop_preferences::read::<Vec<DictationRecord>>(&history_path)?;
        let (sender, receiver) = mpsc::channel();
        let state = Arc::new(Self {
            settings: Mutex::new(settings.clone()),
            history: Mutex::new(history),
            status: Mutex::new(DictationStatus {
                phase: "idle".into(),
                error: None,
            }),
            settings_path,
            history_path,
            busy: AtomicBool::new(false),
            down: Mutex::new(HashSet::new()),
            registered: Mutex::new(Vec::new()),
            capture_until: Mutex::new(None),
            sender,
        });
        // A conflicting OS binding does not prevent the application from opening.
        match settings.validate().and_then(|keys| {
            register_new(app, &[], &keys)?;
            Ok(keys)
        }) {
            Ok(keys) => *state.registered.lock().map_err(|e| e.to_string())? = keys,
            Err(error) => state.set_status(app, "error", Some(error)),
        }
        let worker_state = state.clone();
        let handle = app.clone();
        std::thread::Builder::new()
            .name("desktop-dictation".into())
            .spawn(move || worker::run(handle, worker_state, receiver, recording, speech))
            .map_err(|e| format!("start dictation worker: {e}"))?;
        Ok(state)
    }

    fn set_status(&self, app: &tauri::AppHandle, phase: &str, error: Option<String>) {
        if let Some(state) = app.try_state::<crate::AppState>() {
            let _ = state.runtime_logs.append(
                deepagent_app_core::NewRuntimeLogEntry::info("dictation", "dictation_state")
                    .with_source("desktop-tauri")
                    .with_data(serde_json::json!({"phase": phase, "has_error": error.is_some()})),
            );
        }
        if let Ok(mut status) = self.status.lock() {
            *status = DictationStatus {
                phase: phase.into(),
                error,
            };
            let _ = app.emit("dictation://changed", status.clone());
        }
    }

    fn snapshot(&self) -> Result<DictationSnapshot, String> {
        Ok(DictationSnapshot {
            supported: cfg!(windows),
            settings: self.settings.lock().map_err(|e| e.to_string())?.clone(),
            status: self.status.lock().map_err(|e| e.to_string())?.clone(),
            history: self.history.lock().map_err(|e| e.to_string())?.clone(),
        })
    }
}

/// The plugin callback never blocks the UI on capture, disk I/O or transcription.
pub fn shortcut_event(app: &tauri::AppHandle, shortcut: &Shortcut, event: ShortcutState) {
    let Some(state) = app.try_state::<Arc<Dictation>>() else {
        return;
    };
    // The plugin invokes this while holding its registry mutex. Never acquire
    // our preferences mutex here: saving preferences also registers shortcuts.
    let _ = state
        .sender
        .send((shortcut.id(), event == ShortcutState::Pressed));
}

fn register_new(app: &tauri::AppHandle, old: &[Shortcut], next: &[Shortcut]) -> Result<(), String> {
    let mut added = Vec::new();
    for key in next
        .iter()
        .filter(|key| !old.iter().any(|old| old.id() == key.id()))
    {
        if let Err(error) = app.global_shortcut().register(*key) {
            for key in added {
                let _ = app.global_shortcut().unregister(key);
            }
            return Err(format!("全局快捷键被占用或无法注册：{error}"));
        }
        added.push(*key);
    }
    Ok(())
}

#[tauri::command]
pub fn dictation_snapshot(
    window: tauri::WebviewWindow,
    state: State<'_, Arc<Dictation>>,
) -> Result<DictationSnapshot, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    state.snapshot()
}

#[tauri::command]
pub fn dictation_save(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: State<'_, Arc<Dictation>>,
    settings: DictationSettings,
) -> Result<DictationSnapshot, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    if state.busy.load(Ordering::Acquire) {
        return Err("请先结束当前听写。".into());
    }
    let next = settings.validate()?;
    let mut current = state.settings.lock().map_err(|e| e.to_string())?;
    let mut registered = state.registered.lock().map_err(|e| e.to_string())?;
    let old = registered.clone();
    // Leave old shortcuts intact when registration or persistence fails.
    register_new(&app, &old, &next)?;
    if let Err(error) = crate::desktop_preferences::write(&state.settings_path, &settings) {
        for key in next
            .iter()
            .filter(|key| !old.iter().any(|old| old.id() == key.id()))
        {
            let _ = app.global_shortcut().unregister(*key);
        }
        return Err(error);
    }
    for key in old
        .iter()
        .filter(|key| !next.iter().any(|next| next.id() == key.id()))
    {
        if let Err(error) = app.global_shortcut().unregister(*key) {
            eprintln!("[dictation] unregister old binding failed: {error}");
        }
    }
    *current = settings;
    *registered = next;
    drop(registered);
    drop(current);
    state.set_status(&app, "idle", None);
    state.snapshot()
}

#[tauri::command]
pub fn dictation_shortcut_capture(
    window: tauri::WebviewWindow,
    state: State<'_, Arc<Dictation>>,
    capturing: bool,
) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    if capturing && state.busy.load(Ordering::Acquire) {
        return Err("请先结束当前听写。".into());
    }
    *state.capture_until.lock().map_err(|e| e.to_string())? =
        capturing.then(|| std::time::Instant::now() + std::time::Duration::from_secs(300));
    Ok(())
}

#[tauri::command]
pub fn dictation_clear_history(
    window: tauri::WebviewWindow,
    state: State<'_, Arc<Dictation>>,
) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let mut history = state.history.lock().map_err(|e| e.to_string())?;
    crate::desktop_preferences::write(&state.history_path, &Vec::<DictationRecord>::new())?;
    history.clear();
    Ok(())
}
