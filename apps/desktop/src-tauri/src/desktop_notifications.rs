//! Notification projection of the existing desktop run/approval/question events.
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex};
use tauri::{Manager, State};
use tauri_plugin_notification::NotificationExt;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionMode {
    Always,
    #[default]
    Unfocused,
    Never,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub completion: CompletionMode,
    pub permission: bool,
    pub issue: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            completion: CompletionMode::Unfocused,
            permission: true,
            issue: true,
        }
    }
}

pub struct DesktopNotifications {
    path: PathBuf,
    settings: Mutex<NotificationSettings>,
}

impl DesktopNotifications {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        Ok(Self {
            settings: Mutex::new(super::desktop_preferences::read(&path)?),
            path,
        })
    }
}

#[derive(Clone, Copy)]
pub enum Notice {
    Completed,
    Failed,
    Permission,
    Question,
}

fn enabled(settings: &NotificationSettings, notice: Notice, focused: bool) -> bool {
    match notice {
        Notice::Completed => match settings.completion {
            CompletionMode::Always => true,
            CompletionMode::Unfocused => !focused,
            CompletionMode::Never => false,
        },
        Notice::Permission => settings.permission,
        Notice::Failed | Notice::Question => settings.issue,
    }
}

pub fn notify(app: &tauri::AppHandle, notice: Notice) {
    deliver(app, notice, None);
}

pub fn scheduled(app: &tauri::AppHandle, id: &str, run: &str, status: &str) {
    let notice = if status == "completed" {
        Notice::Completed
    } else {
        Notice::Failed
    };
    deliver(app, notice, Some((id, run)));
}

fn deliver(app: &tauri::AppHandle, notice: Notice, _scheduled: Option<(&str, &str)>) {
    let Some(state) = app.try_state::<DesktopNotifications>() else {
        return;
    };
    let focused = app.webview_windows().into_values().any(|window| {
        (window.label() == "main" || window.label().starts_with("session-"))
            && window.is_focused().unwrap_or(false)
    });
    let allowed = match state.settings.lock() {
        Ok(settings) => enabled(&settings, notice, focused),
        Err(_) => {
            eprintln!("[notifications] preferences lock poisoned");
            return;
        }
    };
    if !allowed {
        return;
    }
    // Never place prompts, tool arguments, question bodies or provider errors in OS notices.
    let body = match notice {
        Notice::Completed => "本轮任务已完成。",
        Notice::Failed => "任务执行失败，请回到应用查看。",
        Notice::Permission => "有一项操作需要你的批准。",
        Notice::Question => "有一个问题等待你的回答。",
    };
    #[cfg(windows)]
    if let Some((id, run)) = _scheduled {
        use tauri::Emitter;
        let destination = (id.to_owned(), run.to_owned());
        let handle = app.clone();
        let toast = tauri_winrt_notification::Toast::new(&app.config().identifier)
            .title("DeepAgent Studio · 自动化")
            .text1(body)
            .on_activated(move |_| {
                if let Some(window) = handle.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                    let _ = window.emit("deepagent:open-scheduled-run", &destination);
                }
                Ok(())
            });
        match toast.show() {
            Ok(()) => return,
            Err(error) => eprintln!("[notifications] scheduled notification failed: {error}"),
        }
    }
    if let Err(error) = app
        .notification()
        .builder()
        .title("DeepAgent Studio")
        .body(body)
        .show()
    {
        eprintln!("[notifications] delivery failed: {error}");
        if let Some(state) = app.try_state::<crate::AppState>() {
            let _ = state.runtime_logs.append(
                deepagent_app_core::NewRuntimeLogEntry::info(
                    "notification",
                    "notification_delivery_failed",
                )
                .with_source("desktop-tauri"),
            );
        }
    }
}

pub fn completion(app: &tauri::AppHandle, status: &str) {
    match status {
        "completed" => notify(app, Notice::Completed),
        "failed" => notify(app, Notice::Failed),
        _ => {} // cancellation is deliberately quiet
    }
}

#[tauri::command]
pub fn desktop_notification_settings(
    window: tauri::Webview,
    state: State<'_, DesktopNotifications>,
) -> Result<NotificationSettings, String> {
    super::desktop_preferences::require_desktop(&window)?;
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn desktop_notification_save(
    window: tauri::Webview,
    app: tauri::AppHandle,
    state: State<'_, DesktopNotifications>,
    settings: NotificationSettings,
) -> Result<NotificationSettings, String> {
    super::desktop_preferences::require_desktop(&window)?;
    let mut current = state.settings.lock().map_err(|e| e.to_string())?;
    if settings.permission
        || settings.issue
        || !matches!(settings.completion, CompletionMode::Never)
    {
        let permission = app
            .notification()
            .request_permission()
            .map_err(|e| e.to_string())?;
        if permission != tauri::plugin::PermissionState::Granted {
            return Err("系统通知权限未开启，请在系统设置中允许 DeepAgent Studio 通知。".into());
        }
    }
    super::desktop_preferences::write(&state.path, &settings)?;
    *current = settings.clone();
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_policy_keeps_independent_controls() {
        let mut settings = NotificationSettings::default();
        assert!(enabled(&settings, Notice::Completed, false));
        assert!(!enabled(&settings, Notice::Completed, true));
        settings.completion = CompletionMode::Never;
        assert!(!enabled(&settings, Notice::Completed, false));
        assert!(enabled(&settings, Notice::Permission, true));
        assert!(enabled(&settings, Notice::Question, false));
        settings.permission = false;
        settings.issue = false;
        assert!(!enabled(&settings, Notice::Permission, false));
        assert!(!enabled(&settings, Notice::Failed, false));
        settings.completion = CompletionMode::Always;
        assert!(enabled(&settings, Notice::Completed, true));
    }
}
