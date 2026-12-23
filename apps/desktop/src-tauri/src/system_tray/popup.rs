//! Only the main webview supplies titles. The popup may act on the current projection only.
use super::{dispatch, trace, Action, Labels, Row, TrayState, TRAY};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, EventTarget, Manager, PhysicalPosition, Webview, Window};

pub const LABEL: &str = "tray-popup";

pub(super) struct Popup {
    labels: Labels,
    rows: Vec<Row>,
    serial: u64,
    active: Option<Placement>,
}

impl Popup {
    pub(super) fn new(labels: Labels) -> Self {
        Self {
            labels,
            rows: Vec::new(),
            serial: 0,
            active: None,
        }
    }

    pub(super) fn sync(&mut self, labels: Labels, rows: Vec<Row>) -> bool {
        let close = self.active.is_some() && rows.is_empty();
        self.labels = labels;
        self.rows = rows;
        close
    }
}

#[derive(Clone, Copy)]
struct Placement {
    origin: PhysicalPosition<i32>,
    scale: f64,
    area: Area,
}

#[derive(Clone, Copy, Serialize)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Serialize)]
struct Open<'a> {
    serial: u64,
    area: Area,
    labels: &'a Labels,
    rows: &'a [Row],
}

pub(super) fn prepare(app: &AppHandle) {
    // Keep the native menu until the renderer has registered its listener.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = tauri::WebviewWindowBuilder::new(
            &app,
            LABEL,
            tauri::WebviewUrl::App("tray.html".into()),
        )
        .title("DeepAgent Studio")
        .inner_size(228., 139.)
        .transparent(true)
        .background_color(tauri::webview::Color(0, 0, 0, 0))
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .build()
        {
            eprintln!("[tray] {error}");
            trace(&app, "tray_popup_unavailable");
        }
    });
}

pub fn allow_invoke(view: &Webview, command: &str) -> bool {
    let popup = view.label() == LABEL;
    let allowed = matches!(
        command,
        "tray_popup_ready" | "tray_popup_layout" | "tray_popup_action"
    );
    popup == allowed && (!popup || view.window().label() == LABEL)
}

#[tauri::command]
pub fn tray_popup_ready(app: AppHandle) -> Result<(), String> {
    let tray = app.tray_by_id(TRAY).ok_or("Tray unavailable")?;
    tray.set_menu(None::<tauri::menu::Menu<tauri::Wry>>)
        .map_err(|e| e.to_string())?;
    app.state::<TrayState>()
        .custom
        .store(true, Ordering::Release);
    trace(&app, "tray_popup_ready");
    Ok(())
}

pub(super) fn open(app: &AppHandle, point: PhysicalPosition<f64>) -> tauri::Result<()> {
    let state = app.state::<TrayState>();
    if !state.custom.load(Ordering::Acquire) {
        return Ok(());
    }
    let window = app.get_window(LABEL).ok_or(tauri::Error::WindowNotFound)?;
    let monitor = window
        .monitor_from_point(point.x, point.y)?
        .ok_or(tauri::Error::WindowNotFound)?;
    let work = monitor.work_area();
    let scale = monitor.scale_factor();
    let area = Area {
        x: ((point.x - work.position.x as f64) / scale).round(),
        y: ((point.y - work.position.y as f64) / scale).round(),
        width: (work.size.width as f64 / scale).floor(),
        height: (work.size.height as f64 / scale).floor(),
    };
    let mut popup = state.popup.lock().unwrap();
    popup.serial += 1;
    popup.active = Some(Placement {
        origin: work.position,
        scale,
        area,
    });
    app.emit_to(
        EventTarget::webview(LABEL),
        "deepagent:tray-open",
        Open {
            serial: popup.serial,
            area,
            labels: &popup.labels,
            rows: &popup.rows,
        },
    )
}

pub(super) fn dismiss(window: &Window) {
    window.state::<TrayState>().popup.lock().unwrap().active = None;
    if window.hide().is_err() {
        trace(window.app_handle(), "tray_popup_hide_failed");
    }
}

pub(super) fn lost_focus(window: &Window) {
    // WebView2 can lose and regain child focus while the same popup HWND
    // is being activated. Only leaving the top-level window closes a menu.
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: GetForegroundWindow returns a borrowed HWND for comparison only.
        let foreground =
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if foreground == hwnd.0 as _ {
            return;
        }
    }
    dismiss(window);
}

#[derive(Deserialize)]
pub struct Bounds {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl Placement {
    fn contains(&self, b: &Bounds) -> bool {
        b.left >= 0.
            && b.top >= 0.
            && b.width > 0.
            && b.height > 0.
            && b.left + b.width <= self.area.width
            && b.top + b.height <= self.area.height
    }
}

#[tauri::command]
pub fn tray_popup_layout(webview: Webview, serial: u64, bounds: Bounds) -> Result<(), String> {
    let window = webview.window();
    let state = window.state::<TrayState>();
    let placement = {
        let popup = state.popup.lock().unwrap();
        popup
            .active
            .filter(|p| popup.serial == serial && p.contains(&bounds))
    };
    let Some(p) = placement else { return Ok(()) };
    let px = |n: f64| (n * p.scale).round() as i32;
    let x = p.origin.x + px(bounds.left);
    let y = p.origin.y + px(bounds.top);
    let width = px(bounds.width);
    let height = px(bounds.height);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
        };
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        // Move and resize in one operation so the primary menu stays under the pointer.
        // SAFETY: hwnd belongs to this live popup. SWP_NOZORDER ignores the second handle.
        if unsafe {
            SetWindowPos(
                hwnd.0 as _,
                std::ptr::null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    #[cfg(not(windows))]
    {
        window
            .set_position(PhysicalPosition::new(x, y))
            .map_err(|e| e.to_string())?;
        window
            .set_size(tauri::PhysicalSize::new(width as u32, height as u32))
            .map_err(|e| e.to_string())?;
    }
    if !window.is_visible().map_err(|e| e.to_string())? {
        // Wry forwards WebView2 focus changes on Windows. Focusing only the
        // host HWND leaves the menu without keyboard input or a blur event.
        window
            .show()
            .and_then(|_| window.set_focus())
            .and_then(|_| webview.set_focus())
            .map_err(|e| e.to_string())?;
        trace(window.app_handle(), "tray_popup_shown");
    }
    Ok(())
}

#[tauri::command]
pub fn tray_popup_action(
    window: Window,
    serial: u64,
    action: Option<Action>,
) -> Result<(), String> {
    let state = window.state::<TrayState>();
    {
        let popup = state.popup.lock().unwrap();
        if popup.serial != serial || popup.active.is_none() {
            return if action.is_none() {
                Ok(())
            } else {
                Err("Inactive tray menu".into())
            };
        }
        if let Some(Action::Session(id)) = &action {
            if !popup.rows.iter().any(|row| &row.id == id) {
                return Err("Conversation no longer available".into());
            }
        }
    }
    dismiss(&window);
    if let Some(action) = action {
        dispatch(window.app_handle(), action);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_are_relative_to_the_selected_monitor_work_area() {
        let p = Placement {
            origin: PhysicalPosition::new(-1920, 0),
            scale: 1.5,
            area: Area {
                x: 1240.,
                y: 716.,
                width: 1280.,
                height: 690.,
            },
        };
        let mut b = Bounds {
            left: 400.,
            top: 230.,
            width: 880.,
            height: 460.,
        };
        assert!(p.contains(&b));
        b.left += 1.;
        assert!(!p.contains(&b));
        b.left = -1.;
        assert!(!p.contains(&b));
    }
}
