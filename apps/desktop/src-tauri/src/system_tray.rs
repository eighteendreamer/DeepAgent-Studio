//! The tray menu is a projection of the main window's visible conversations.
use deepagent_app_core::NewRuntimeLogEntry;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, EventTarget, Manager, Webview, Window, WindowEvent, Wry,
};

pub mod popup;

const TRAY: &str = "deepagent-tray";
const RECENT: usize = 3;
const SESSION: &str = "tray:session:";

struct TrayState {
    exiting: AtomicBool,
    custom: AtomicBool,
    popup: std::sync::Mutex<popup::Popup>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Labels {
    recent: String,
    more: String,
    new_chat: String,
    feedback: String,
    exit: String,
    show: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Row {
    id: String,
    title: String,
    project: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    New,
    Feedback,
    Exit,
    Session(String),
}

fn action(id: &str) -> Option<Action> {
    match id {
        "tray:new" => Some(Action::New),
        "tray:feedback" => Some(Action::Feedback),
        "tray:exit" => Some(Action::Exit),
        _ => id
            .strip_prefix(SESSION)
            .filter(|id| !id.is_empty())
            .map(|id| Action::Session(id.into())),
    }
}

fn trace(app: &AppHandle, event: &str) {
    if let Some(state) = app.try_state::<crate::AppState>() {
        let _ = state
            .runtime_logs
            .append(NewRuntimeLogEntry::info("tray", event).with_source("desktop-tauri"));
    }
}

// Native menus interpret ampersands as accelerators and tabs as column breaks.
fn caption(value: &str, limit: usize) -> String {
    let mut chars = value
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c });
    let mut text: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        text.push('…');
    }
    text.replace('&', "&&")
}

fn conversation(app: &AppHandle, row: &Row, limit: usize) -> tauri::Result<MenuItem<Wry>> {
    let title = caption(&row.title, limit);
    let project = caption(&row.project, 24);
    let separator = if cfg!(windows) { "\t" } else { "   ·   " };
    MenuItem::with_id(
        app,
        format!("{SESSION}{}", row.id),
        format!("{title}{separator}{project}"),
        true,
        None::<&str>,
    )
}

fn menu(app: &AppHandle, labels: &Labels, rows: &[Row]) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let item =
        |id: &str, text: &str, enabled| MenuItem::with_id(app, id, text, enabled, None::<&str>);
    // Linux indicators do not report tray clicks.
    if cfg!(target_os = "linux") {
        menu.append(&item("tray:show", &labels.show, true)?)?;
    }
    if !rows.is_empty() {
        menu.append(&item("tray:recent", &labels.recent, false)?)?;
        for row in rows.iter().take(RECENT) {
            menu.append(&conversation(app, row, 22)?)?;
        }
        let more = Submenu::new(app, &labels.more, true)?;
        for row in rows {
            more.append(&conversation(app, row, 48)?)?;
        }
        menu.append(&more)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&item("tray:new", &labels.new_chat, true)?)?;
    menu.append(&item("tray:feedback", &labels.feedback, true)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&item("tray:exit", &labels.exit, true)?)?;
    Ok(menu)
}

fn restore(app: &AppHandle) -> tauri::Result<()> {
    // A workspace browser can add child webviews to the main native window.
    let window = app.get_window("main").ok_or(tauri::Error::WindowNotFound)?;
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    trace(app, "tray_restored");
    Ok(())
}

fn menu_event(app: &AppHandle, event: MenuEvent) {
    if event.id() == "tray:show" {
        if restore(app).is_err() {
            trace(app, "tray_restore_failed");
        }
        return;
    }
    let Some(action) = action(event.id().as_ref()) else {
        return;
    };
    dispatch(app, action);
}

fn dispatch(app: &AppHandle, action: Action) {
    let state = app.state::<TrayState>();
    if action == Action::Exit {
        if state.exiting.swap(true, Ordering::AcqRel) {
            return;
        }
        trace(app, "tray_exit_requested");
        // Let the main renderer install a staged update. A hung or reloading
        // webview must never trap the user in the background process.
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            if handle.state::<TrayState>().exiting.load(Ordering::Acquire) {
                trace(&handle, "tray_exit_timeout");
                handle.exit(0);
            }
        });
    } else if restore(app).is_err() {
        trace(app, "tray_restore_failed");
        return;
    }
    if app
        .emit_to(
            EventTarget::webview("main"),
            "deepagent:tray-action",
            &action,
        )
        .is_err()
    {
        trace(app, "tray_dispatch_failed");
        if action == Action::Exit {
            app.exit(0);
        }
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() == popup::LABEL {
        match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                popup::dismiss(window);
            }
            WindowEvent::Focused(false) => popup::lost_focus(window),
            _ => {}
        }
        return;
    }
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() != "main" || window.try_state::<TrayState>().is_none() {
        return;
    }
    match window.hide() {
        Ok(()) => {
            api.prevent_close();
            trace(window.app_handle(), "tray_hidden");
        }
        Err(_) => trace(window.app_handle(), "tray_hide_failed"),
    }
}

pub fn install(app: &AppHandle) {
    let Some(icon) = app.default_window_icon() else {
        trace(app, "tray_icon_missing");
        return;
    };
    let labels = Labels {
        recent: "最近".into(),
        more: "更多".into(),
        new_chat: "新建对话".into(),
        feedback: "反馈".into(),
        exit: "退出".into(),
        show: "显示主窗口".into(),
    };
    let result = menu(app, &labels, &[]).and_then(|initial| {
        TrayIconBuilder::with_id(TRAY)
            .icon(icon.clone())
            .tooltip("DeepAgent Studio")
            .menu(&initial)
            .show_menu_on_left_click(false)
            .on_menu_event(menu_event)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } = event
                {
                    if popup::open(tray.app_handle(), position).is_err() {
                        trace(tray.app_handle(), "tray_popup_open_failed");
                    }
                } else if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    if restore(tray.app_handle()).is_err() {
                        trace(tray.app_handle(), "tray_restore_failed");
                    }
                }
            })
            .build(app)
    });
    match result {
        Ok(_) => {
            app.manage(TrayState {
                exiting: AtomicBool::new(false),
                custom: AtomicBool::new(false),
                popup: std::sync::Mutex::new(popup::Popup::new(labels)),
            });
            if cfg!(windows) {
                popup::prepare(app);
            }
            trace(app, "tray_ready");
        }
        Err(error) => {
            eprintln!("[tray] {error}");
            trace(app, "tray_install_failed");
        }
    }
}

fn require_main(window: &Webview) -> Result<(), String> {
    if window.label() == "main" && window.window().label() == "main" {
        Ok(())
    } else {
        Err("Only the main view can manage the tray".into())
    }
}

#[tauri::command]
pub fn tray_sync(
    app: AppHandle,
    window: Webview,
    labels: Labels,
    rows: Vec<Row>,
) -> Result<bool, String> {
    require_main(&window)?;
    let Some(tray) = app.tray_by_id(TRAY) else {
        return Ok(false);
    };
    let state = app.state::<TrayState>();
    if !state.custom.load(Ordering::Acquire) {
        let next = menu(&app, &labels, &rows).map_err(|e| e.to_string())?;
        tray.set_menu(Some(next)).map_err(|e| e.to_string())?;
    }
    if cfg!(windows) {
        let close = state.popup.lock().unwrap().sync(labels, rows);
        if close {
            if let Some(window) = app.get_window(popup::LABEL) {
                popup::dismiss(&window);
            }
        }
    }
    Ok(true)
}

#[tauri::command]
pub fn tray_finish_exit(
    app: AppHandle,
    window: Webview,
    update_failed: bool,
) -> Result<(), String> {
    require_main(&window)?;
    if !app
        .try_state::<TrayState>()
        .is_some_and(|s| s.exiting.swap(false, Ordering::AcqRel))
    {
        return Err("No tray exit requested".into());
    }
    trace(
        &app,
        if update_failed {
            "tray_update_failed"
        } else {
            "tray_exit"
        },
    );
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_captions_keep_text_in_one_column() {
        assert_eq!(caption(" A&B\t中\n文\0 ", 24), "A&&B 中 文 ");
        assert_eq!(caption("对话🌙和项目", 3), "对话🌙…");
    }

    #[test]
    fn menu_identity_survives_reordering_and_duplicate_titles() {
        assert_eq!(
            action("tray:session:second"),
            Some(Action::Session("second".into()))
        );
        assert_eq!(action("tray:session:"), None);
        assert_eq!(action("some-other-menu"), None);
        assert_eq!(
            serde_json::to_string(&Action::Session("first".into())).unwrap(),
            r#"{"session":"first"}"#
        );
        assert_eq!(serde_json::to_string(&Action::Exit).unwrap(), r#""exit""#);
    }
}
