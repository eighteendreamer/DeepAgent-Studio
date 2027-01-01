//! Native desktop pet window and commands. Creation uses the shared model and media services.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use crate::pet_store::{
    clamp_position, Catalog, PetStore, Position, Preferences, PreferencesPatch, Rect, MAX_SIZE,
    MIN_SIZE,
};

#[path = "pet_motion.rs"]
mod motion;

const WINDOW_LABEL: &str = "desktop-pet";
const STAGE_TOP: f64 = 88.0;
const STAGE_BOTTOM: f64 = 40.0;
// A 192 px menu, with room for the cursor offset and collision padding.
const MENU_GUTTER_X: f64 = 208.0;
const MENU_GUTTER_Y: f64 = 64.0;

fn pet_frame(size: u32) -> tauri::LogicalSize<f64> {
    let width = f64::from(size);
    tauri::LogicalSize::new(width, width * 9.0 / 16.0 + STAGE_TOP + STAGE_BOTTOM)
}

// Preferences store the original pet frame's origin, without menu gutters.
fn offset_position(position: Position, scale: f64, direction: f64) -> Position {
    Position {
        x: position.x + (MENU_GUTTER_X * scale * direction).round() as i32,
        y: position.y + (MENU_GUTTER_Y * scale * direction).round() as i32,
    }
}

fn visible_menu_bounds(
    origin: Position,
    size: tauri::PhysicalSize<u32>,
    scale: f64,
    area: Rect,
) -> Option<Rect> {
    let wx = f64::from(origin.x);
    let wy = f64::from(origin.y);
    let x = wx.max(area.x);
    let y = wy.max(area.y);
    let width = (wx + f64::from(size.width)).min(area.x + area.width) - x;
    let height = (wy + f64::from(size.height)).min(area.y + area.height) - y;
    (width > 0.0 && height > 0.0).then_some(Rect {
        x: (x - wx) / scale,
        y: (y - wy) / scale,
        width: width / scale,
        height: height / scale,
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PetSnapshot {
    catalog: Catalog,
    assets_ready: bool,
    missing_packs: Vec<String>,
    resource_root: String,
    preferences: Preferences,
    visible: bool,
    stage_top: f64,
    stage_left: f64,
    size_min: u32,
    size_max: u32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Interaction {
    regions: Vec<Rect>,
    menu_open: bool,
}

pub struct PetManager {
    pub(crate) store: Mutex<PetStore>,
    assets: crate::pet_store::PetAssets,
    interaction: Mutex<Interaction>,
    ready: AtomicBool,
    lifecycle: Mutex<()>,
    download: Mutex<()>,
    roam: Mutex<Option<motion::Roam>>,
}

impl PetManager {
    fn stop_roam(&self) -> Result<(), String> {
        *self.roam.lock().map_err(|e| e.to_string())? = None;
        Ok(())
    }

    fn preferences(&self) -> Result<Preferences, String> {
        self.store.lock().map_err(|e| e.to_string())?.preferences()
    }

    fn snapshot(&self, app: &tauri::AppHandle) -> Result<PetSnapshot, String> {
        let (preferences, catalog, resource_root, missing_packs) = {
            let mut store = self.store.lock().map_err(|e| e.to_string())?;
            (
                store.preferences()?,
                store.snapshot_assets(),
                store.root.clone(),
                store.missing_packs(),
            )
        };
        Ok(PetSnapshot {
            assets_ready: self.assets.ready(),
            missing_packs,
            preferences,
            catalog,
            resource_root: resource_root.to_string_lossy().into_owned(),
            stage_top: STAGE_TOP + MENU_GUTTER_Y,
            stage_left: MENU_GUTTER_X,
            size_min: MIN_SIZE,
            size_max: MAX_SIZE,
            visible: app
                .get_webview_window(WINDOW_LABEL)
                .is_some_and(|w| w.is_visible().unwrap_or(false)),
        })
    }

    fn sync_window(&self, app: &tauri::AppHandle, reset: bool) -> Result<(), String> {
        self.stop_roam()?;
        let preferences = self.preferences()?;
        if !preferences.awake() {
            if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
                window.hide().map_err(|e| e.to_string())?;
                emit_to_pet(app, "pet://visibility", false).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        self.assets.install()?;
        let window = match app.get_webview_window(WINDOW_LABEL) {
            Some(window) => window,
            None => {
                self.ready.store(false, Ordering::Release);
                *self.interaction.lock().map_err(|e| e.to_string())? = Interaction::default();
                tauri::WebviewWindowBuilder::new(
                    app,
                    WINDOW_LABEL,
                    tauri::WebviewUrl::App("pet.html".into()),
                )
                .title("DeepAgent Studio · 桌宠")
                .inner_size(overlay.width, overlay.height)
                .transparent(true)
                .background_color(tauri::webview::Color(0, 0, 0, 0))
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .maximizable(false)
                .minimizable(false)
                .skip_taskbar(true)
                .always_on_top(preferences.always_on_top)
                .focused(false)
                .visible(false)
                .build()
                .map_err(|error| format!("创建桌宠窗口失败：{error}"))?
            }
        };
        window
            .set_always_on_top(preferences.always_on_top)
            .map_err(|e| e.to_string())?;
        let (origin, scale, frame) = restore_position(&window, &preferences, preferences.size, reset)?;
        let overlay = tauri::LogicalSize::new(
            frame.width + 2.0 * MENU_GUTTER_X,
            frame.height + 2.0 * MENU_GUTTER_Y,
        );
        window
            .set_position(tauri::PhysicalPosition::new(origin.x, origin.y))
            .map_err(|e| e.to_string())?;
        window
            .set_size(overlay.to_physical::<u32>(scale))
            .map_err(|e| e.to_string())?;
        if self.ready.load(Ordering::Acquire) {
            window.show().map_err(|e| e.to_string())?;
            emit_to_pet(app, "pet://visibility", true).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn update(
        &self,
        app: &tauri::AppHandle,
        patch: PreferencesPatch,
    ) -> Result<Preferences, String> {
        let _lifecycle = self.lifecycle.lock().map_err(|e| e.to_string())?;
        let next = patch.apply(&self.preferences()?);
        if next.awake() {
            self.assets.install()?;
        }
        self.store
            .lock()
            .map_err(|e| e.to_string())?
            .save(next.clone())?;
        self.sync_window(app, false)?;
        app.emit("pet://preferences", &next)
            .map_err(|e| e.to_string())?;
        Ok(next)
    }
}

fn monitor_rect(monitor: &tauri::Monitor) -> Rect {
    let area = monitor.work_area();
    Rect {
        x: f64::from(area.position.x),
        y: f64::from(area.position.y),
        width: f64::from(area.size.width),
        height: f64::from(area.size.height),
    }
}

fn monitor_areas(window: &tauri::WebviewWindow) -> Result<Vec<Rect>, String> {
    window
        .available_monitors()
        .map(|monitors| monitors.iter().map(monitor_rect).collect())
        .map_err(|e| e.to_string())
}

fn restore_position(
    window: &tauri::WebviewWindow,
    preferences: &Preferences,
    preferred_size: u32,
    reset: bool,
) -> Result<(Position, f64, tauri::LogicalSize<f64>), String> {
    let requested = preferences.position.filter(|_| !reset);
    let primary = window.primary_monitor().map_err(|e| e.to_string())?;
    let target = if let Some(position) = requested {
        window
            .monitor_from_point(f64::from(position.x), f64::from(position.y))
            .map_err(|e| e.to_string())?
    } else {
        None
    };
    let monitor = target.as_ref().or(primary.as_ref());
    let scale = monitor
        .map(tauri::Monitor::scale_factor)
        .unwrap_or(window.scale_factor().map_err(|e| e.to_string())?);
    let area = monitor.map(monitor_rect).unwrap_or(Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    });
    let size = fit_pet_size(preferred_size, scale, &area);
    let frame = pet_frame(size);
    let size = frame.to_physical::<u32>(scale);
    let position = requested.unwrap_or_else(|| Position {
        x: (area.x + area.width - f64::from(size.width) - 24.0) as i32,
        y: (area.y + area.height - f64::from(size.height) - 24.0) as i32,
    });
    let clamped = clamp_position(
        position,
        f64::from(size.width),
        f64::from(size.height),
        &monitor_areas(window)?,
    );
    Ok((offset_position(clamped, scale, -1.0), scale, frame))
}

fn fit_pet_size(preferred: u32, scale: f64, area: &Rect) -> u32 {
    let safe_scale = scale.max(0.01);
    let logical_width = area.width / safe_scale;
    let logical_height = area.height / safe_scale;
    let width_limit = logical_width - 2.0 * MENU_GUTTER_X;
    let height_limit = (logical_height - 2.0 * MENU_GUTTER_Y - STAGE_TOP - STAGE_BOTTOM) * 16.0 / 9.0;
    let limit = width_limit.min(height_limit).max(1.0).floor() as u32;
    preferred.min(limit).max(1)
}

fn authorize(window: &tauri::Webview) -> Result<(), String> {
    if window.label() == WINDOW_LABEL && window.window().label() == WINDOW_LABEL {
        Ok(())
    } else {
        crate::desktop_preferences::require_desktop(window)
    }
}

fn pet_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == WINDOW_LABEL {
        Ok(())
    } else {
        Err("此操作仅允许桌宠窗口调用".into())
    }
}

fn authorize_creation(window: &tauri::Webview) -> Result<(), String> {
    if window.label() == WINDOW_LABEL {
        return Err("桌宠窗口不能制作角色".into());
    }
    authorize(window)
}

#[tauri::command]
pub async fn pet_install_custom(
    app: tauri::AppHandle,
    window: tauri::Webview,
    id: String,
) -> Result<String, String> {
    authorize_creation(&window)?;
    crate::run_blocking(move || {
        let manager = app.state::<PetManager>();
        let character = manager
            .store
            .lock()
            .map_err(|e| e.to_string())?
            .install_custom(&id)?;
        app.emit("pet://catalog", ()).map_err(|e| e.to_string())?;
        Ok(character.id)
    })
    .await
}

#[tauri::command]
pub async fn pet_discard_preview(
    app: tauri::AppHandle,
    window: tauri::Webview,
    id: String,
) -> Result<(), String> {
    authorize_creation(&window)?;
    crate::run_blocking(move || {
        app.state::<PetManager>()
            .store
            .lock()
            .map_err(|e| e.to_string())?
            .discard_preview(&id)
    })
    .await
}

#[tauri::command]
pub async fn pet_get_state(
    app: tauri::AppHandle,
    window: tauri::Webview,
) -> Result<PetSnapshot, String> {
    authorize(&window)?;
    crate::resource_read(&app, "pet_get_state", |app| {
        app.state::<PetManager>().snapshot(app)
    })
    .await
}

#[tauri::command]
pub async fn pet_prepare_assets(
    app: tauri::AppHandle,
    window: tauri::Webview,
) -> Result<(), String> {
    authorize_creation(&window)?;
    crate::resource_read(&app, "pet_prepare_assets", |app| {
        app.state::<PetManager>().assets.install()
    })
    .await
}

#[tauri::command]
pub async fn pet_download_character(
    app: tauri::AppHandle,
    window: tauri::Webview,
    id: String,
) -> Result<(), String> {
    authorize_creation(&window)?;
    crate::resource_read(&app, "pet_download_character", move |app| {
        let manager = app.state::<PetManager>();
        let _guard = manager.download.try_lock().map_err(|_| "桌宠正在下载")?;
        let plan = manager
            .store
            .lock()
            .map_err(|e| e.to_string())?
            .download_plan(&id)?;
        if let Some(plan) = plan {
            report(app, "pet_download_started", &id);
            if let Err(error) = plan.install(|percent| {
                let _ = app.emit("pet://download", (&id, percent));
            }) {
                report(app, "pet_download_failed", &format!("{id}: {error}"));
                return Err(error);
            }
            report(app, "pet_download_installed", &id);
        }
        app.emit("pet://catalog", ()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn pet_get_preferences(
    app: tauri::AppHandle,
    window: tauri::Webview,
) -> Result<Preferences, String> {
    authorize(&window)?;
    crate::run_blocking(move || app.state::<PetManager>().preferences()).await
}

#[tauri::command]
pub async fn pet_update_preferences(
    app: tauri::AppHandle,
    window: tauri::Webview,
    patch: PreferencesPatch,
) -> Result<Preferences, String> {
    authorize(&window)?;
    tauri::async_runtime::spawn_blocking(move || app.state::<PetManager>().update(&app, patch))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn pet_ready(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    manager: State<'_, PetManager>,
) -> Result<(), String> {
    pet_window(&window)?;
    manager.ready.store(true, Ordering::Release);
    if manager.preferences()?.awake() {
        window.show().map_err(|e| e.to_string())?;
        emit_to_pet(&app, "pet://visibility", true).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn pet_set_interaction(
    window: tauri::WebviewWindow,
    manager: State<'_, PetManager>,
    interaction: Interaction,
) -> Result<(), String> {
    pet_window(&window)?;
    if interaction.regions.len() > 16
        || interaction.regions.iter().any(|rect| {
            [rect.x, rect.y, rect.width, rect.height]
                .iter()
                .any(|value| !value.is_finite())
                || rect.width < 0.0
                || rect.height < 0.0
                || rect.width > 2000.0
                || rect.height > 2000.0
        })
    {
        return Err("桌宠交互区域无效".into());
    }
    if interaction.menu_open {
        manager.stop_roam()?;
    }
    *manager.interaction.lock().map_err(|e| e.to_string())? = interaction;
    Ok(())
}

// Native Windows dragging owns pointer capture; WebView2 doesn't always see the release.
#[cfg(windows)]
fn mouse_button_held() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;
    // Check both physical buttons so swapped primary buttons also work.
    unsafe { GetAsyncKeyState(VK_LBUTTON) < 0 || GetAsyncKeyState(VK_RBUTTON) < 0 }
}

#[tauri::command]
pub async fn pet_start_drag(window: tauri::WebviewWindow) -> Result<(), String> {
    pet_window(&window)?;
    window.state::<PetManager>().stop_roam()?;
    window.start_dragging().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    while mouse_button_held() && window.is_visible().unwrap_or(false) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

#[tauri::command]
pub fn pet_roam(
    window: tauri::WebviewWindow,
    request: Option<motion::Request>,
) -> Result<Option<bool>, String> {
    pet_window(&window)?;
    let manager = window.state::<PetManager>();
    manager.stop_roam()?;
    let Some(request) = request else {
        return Ok(None);
    };
    if !window.is_visible().map_err(|e| e.to_string())?
        || manager
            .interaction
            .lock()
            .map_err(|e| e.to_string())?
            .menu_open
    {
        return Ok(None);
    }
    #[cfg(windows)]
    if mouse_button_held() {
        return Ok(None);
    }
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    let origin = Position {
        x: origin.x,
        y: origin.y,
    };
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let frame = offset_position(origin, scale, 1.0);
    let (_size, movement) = {
        let mut store = manager.store.lock().map_err(|e| e.to_string())?;
        let preferences = store.preferences()?;
        // A queued playback callback may arrive after a manual character change.
        if !preferences.awake() || preferences.character_id != request.character_id {
            return Ok(None);
        }
        let movement = store
            .catalog
            .characters
            .iter()
            .find(|character| character.id == preferences.character_id)
            .and_then(|character| character.actions.get(&request.action_name))
            .and_then(|action| action.movement)
            .ok_or("当前宠物没有这个走动动作")?;
        (preferences.size, movement)
    };
    let inner_width = window.inner_size().map_err(|e| e.to_string())?.width;
    let gutter = (2.0 * MENU_GUTTER_X * scale).round() as u32;
    let width = inner_width.saturating_sub(gutter);
    if width == 0 {
        return Ok(None);
    }
    let Some(monitor) = window
        .monitor_from_point(
            f64::from(frame.x) + f64::from(width) / 2.0,
            f64::from(frame.y),
        )
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let Some(roam) = motion::Roam::plan(
        origin,
        frame,
        width,
        monitor_rect(&monitor),
        scale,
        request,
        movement,
    ) else {
        return Ok(None);
    };
    let started = roam.started;
    let right = roam.goes_right();
    *manager.roam.lock().map_err(|e| e.to_string())? = Some(roam);
    tauri::async_runtime::spawn(advance_roam(window.clone(), started));
    Ok(Some(right))
}

async fn advance_roam(window: tauri::WebviewWindow, started: Instant) {
    loop {
        tokio::time::sleep(Duration::from_millis(16)).await;
        // Keep only one tick queued if the desktop thread is busy.
        let (completed, tick) = tokio::sync::oneshot::channel();
        let target = window.clone();
        if let Err(error) = window.run_on_main_thread(move || {
            let _ = completed.send(roam_tick(&target, started));
        }) {
            if let Ok(mut slot) = window.state::<PetManager>().roam.lock() {
                slot.take_if(|roam| roam.started == started);
            }
            report(window.app_handle(), "pet_roam_failed", &error.to_string());
            return;
        }
        if !matches!(tick.await, Ok(true)) {
            return;
        }
    }
}

fn roam_tick(window: &tauri::WebviewWindow, started: Instant) -> bool {
    let manager = window.state::<PetManager>();
    let Ok(mut active) = manager.roam.lock() else {
        return false;
    };
    let Some(roam) = active.as_mut().filter(|roam| roam.started == started) else {
        return false;
    };
    let (next, done) = roam.advance(started.elapsed());
    let moved = next.map_or(Ok(()), |next| {
        window.set_position(tauri::PhysicalPosition::new(next.x, next.y))
    });
    if done || moved.is_err() {
        *active = None;
    }
    drop(active);
    if let Err(error) = moved {
        report(window.app_handle(), "pet_roam_failed", &error.to_string());
        return false;
    }
    !done
}

#[tauri::command]
pub async fn pet_reset_position(
    app: tauri::AppHandle,
    window: tauri::Webview,
) -> Result<(), String> {
    authorize(&window)?;
    crate::run_blocking(move || {
        let manager = app.state::<PetManager>();
        let _lifecycle = manager.lifecycle.lock().map_err(|e| e.to_string())?;
        {
            let mut store = manager.store.lock().map_err(|e| e.to_string())?;
            let mut preferences = store.preferences()?;
            preferences.position = None;
            store.save(preferences)?;
        }
        manager.sync_window(&app, true)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkSnapshot {
    active_runs: usize,
    pending_approvals: u64,
    running_actions: u64,
}

#[tauri::command]
pub async fn pet_work_snapshot(
    window: tauri::WebviewWindow,
    state: State<'_, crate::AppState>,
) -> Result<WorkSnapshot, String> {
    pet_window(&window)?;
    let chat = state.chat.clone();
    crate::run_blocking(move || {
        let readiness = chat.coordinator_readiness().map_err(|e| e.to_string())?;
        Ok(WorkSnapshot {
            active_runs: readiness.active_runs,
            pending_approvals: readiness.pending_approvals,
            running_actions: readiness.running_actions,
        })
    })
    .await
}

#[tauri::command]
pub fn pet_open_main(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    pet_window(&window)?;
    let main = app.get_webview_window("main").ok_or("主窗口不存在")?;
    main.unminimize().map_err(|e| e.to_string())?;
    main.show().map_err(|e| e.to_string())?;
    main.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pet_render_failed(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    error: String,
) -> Result<(), String> {
    pet_window(&window)?;
    report(
        &app,
        "pet_render_failed",
        &error.chars().take(400).collect::<String>(),
    );
    Ok(())
}

pub fn setup(app: &tauri::AppHandle, root: PathBuf) {
    let development = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/pets/dsh-pet");
    let source = if cfg!(debug_assertions) && development.is_dir() {
        development
    } else {
        app.path()
            .resource_dir()
            .unwrap_or_default()
            .join("resources/pets/dsh-pet")
    };
    let store = PetStore::new(root, source);
    app.manage(PetManager {
        assets: store.assets(),
        store: Mutex::new(store),
        interaction: Mutex::new(Interaction::default()),
        ready: AtomicBool::new(false),
        lifecycle: Mutex::new(()),
        download: Mutex::new(()),
        roam: Mutex::new(None),
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let startup = app.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let manager = startup.state::<PetManager>();
            let _lifecycle = manager.lifecycle.lock().map_err(|e| e.to_string())?;
            manager.sync_window(&startup, false)
        })
        .await;
        if let Err(error) = result.unwrap_or_else(|error| Err(error.to_string())) {
            report(&app, "pet_startup_failed", &error);
        }
        pointer_loop(app).await;
    });
}

fn report(app: &tauri::AppHandle, event: &str, error: &str) {
    eprintln!("{event}: {error}");
    if let Some(state) = app.try_state::<crate::AppState>() {
        let _ = state.runtime_logs.append(
            deepagent_app_core::NewRuntimeLogEntry::info("pet", event)
                .with_source("desktop-tauri")
                .with_message(error),
        );
    }
}

async fn pointer_loop(app: tauri::AppHandle) {
    let mut ignoring = None;
    let mut last_position = None;
    let mut moved_at = Instant::now();
    let mut checked_at = Instant::now();
    let mut saved_position = None;
    let mut geometry = None;
    let mut menu_bounds = None;
    loop {
        tokio::time::sleep(Duration::from_millis(80)).await;
        let Some(window) = app.get_webview_window(WINDOW_LABEL) else {
            ignoring = None;
            last_position = None;
            saved_position = None;
            geometry = None;
            menu_bounds = None;
            tokio::time::sleep(Duration::from_millis(400)).await;
            continue;
        };
        if !window.is_visible().unwrap_or(false) {
            continue;
        }
        let manager = app.state::<PetManager>();
        let result = (|| -> Result<(), String> {
            let cursor = window.cursor_position().map_err(|e| e.to_string())?;
            let origin = window.inner_position().map_err(|e| e.to_string())?;
            let scale = window.scale_factor().map_err(|e| e.to_string())?;
            let local_x = (cursor.x - f64::from(origin.x)) / scale;
            let local_y = (cursor.y - f64::from(origin.y)) / scale;
            let interaction = manager.interaction.lock().map_err(|e| e.to_string())?;
            let ignore = !interaction.menu_open
                && !interaction
                    .regions
                    .iter()
                    .any(|rect| rect.contains(local_x, local_y));
            drop(interaction);
            if ignoring != Some(ignore) {
                window
                    .set_ignore_cursor_events(ignore)
                    .map_err(|e| e.to_string())?;
                ignoring = Some(ignore);
            }
            let origin = Position {
                x: origin.x,
                y: origin.y,
            };
            let position = offset_position(origin, scale, 1.0);
            let size = window.inner_size().map_err(|e| e.to_string())?;
            let refresh = checked_at.elapsed() >= Duration::from_secs(3);
            let current_geometry = (origin, size, scale);
            if geometry != Some(current_geometry) || refresh {
                let center_x = f64::from(origin.x) + f64::from(size.width) / 2.0;
                let center_y = f64::from(origin.y) + f64::from(size.height) / 2.0;
                let bounds = window
                    .monitor_from_point(center_x, center_y)
                    .map_err(|e| e.to_string())?
                    .and_then(|monitor| {
                        visible_menu_bounds(origin, size, scale, monitor_rect(&monitor))
                    });
                if menu_bounds != bounds {
                    emit_to_pet(&app, "pet://menu-bounds", bounds).map_err(|e| e.to_string())?;
                    menu_bounds = bounds;
                }
                geometry = Some(current_geometry);
            }
            if last_position != Some(position) {
                last_position = Some(position);
                moved_at = Instant::now();
            } else if saved_position != Some(position)
                && moved_at.elapsed() >= Duration::from_millis(600)
            {
                let mut store = manager.store.lock().map_err(|e| e.to_string())?;
                let mut preferences = store.preferences()?;
                if preferences.position != Some(position) {
                    preferences.position = Some(position);
                    store.save(preferences)?;
                }
                saved_position = Some(position);
            }
            if refresh {
                let offset = offset_position(Position { x: 0, y: 0 }, scale, 1.0);
                let clamped = clamp_position(
                    position,
                    f64::from(size.width) - 2.0 * f64::from(offset.x),
                    f64::from(size.height) - 2.0 * f64::from(offset.y),
                    &monitor_areas(&window)?,
                );
                if clamped != position {
                    let next_origin = offset_position(clamped, scale, -1.0);
                    window
                        .set_position(tauri::PhysicalPosition::new(next_origin.x, next_origin.y))
                        .map_err(|e| e.to_string())?;
                }
                checked_at = Instant::now();
            }
            Ok(())
        })();
        if let Err(error) = result {
            report(&app, "pet_window_update_failed", &error);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

pub fn on_event(app: &tauri::AppHandle, event: &tauri::RunEvent) {
    if let tauri::RunEvent::WindowEvent {
        label,
        event: tauri::WindowEvent::Destroyed,
        ..
    } = event
    {
        if label == "main" || label.starts_with("session-") {
            let workbench_open = app
                .webview_windows()
                .keys()
                .any(|label| label == "main" || label.starts_with("session-"));
            if !workbench_open {
                if let Some(pet) = app.get_webview_window(WINDOW_LABEL) {
                    if let Err(error) = pet.destroy() {
                        report(app, "pet_shutdown_failed", &error.to_string());
                    }
                }
            }
        }
    }
}

fn emit_to_pet<T: Serialize + Clone>(
    app: &tauri::AppHandle,
    event: &str,
    payload: T,
) -> tauri::Result<()> {
    app.emit_to(
        tauri::EventTarget::webview_window(WINDOW_LABEL),
        event,
        payload,
    )
}

pub fn notify_completion(app: &tauri::AppHandle, status: &str) {
    if app.get_webview_window(WINDOW_LABEL).is_some() && matches!(status, "completed" | "failed") {
        if let Err(error) = emit_to_pet(app, "pet://completed", status) {
            report(
                app,
                "pet_completion_notification_failed",
                &error.to_string(),
            );
        }
    }
}

pub fn allow_invoke(invoke: &tauri::ipc::Invoke<tauri::Wry>) -> bool {
    invoke.message.webview_ref().label() != WINDOW_LABEL
        || matches!(
            invoke.message.command(),
            "pet_get_state"
                | "pet_update_preferences"
                | "pet_ready"
                | "pet_set_interaction"
                | "pet_start_drag"
                | "pet_roam"
                | "pet_reset_position"
                | "pet_work_snapshot"
                | "pet_open_main"
                | "pet_render_failed"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_padding_preserves_saved_pet_position_at_fractional_scale() {
        let saved = Position { x: -320, y: 734 };
        let origin = offset_position(saved, 1.25, -1.0);
        assert_eq!(origin, Position { x: -580, y: 654 });
        assert_eq!(offset_position(origin, 1.25, 1.0), saved);
    }

    #[test]
    fn pet_size_fits_the_work_area_after_display_scaling() {
        let normal = Rect { x: 0.0, y: 0.0, width: 1920.0, height: 1040.0 };
        assert_eq!(fit_pet_size(800, 1.0, &normal), 800);

        let scaled_small = Rect { x: 0.0, y: 0.0, width: 1366.0, height: 768.0 };
        assert_eq!(fit_pet_size(800, 1.5, &scaled_small), 455);
    }

    #[test]
    fn menu_bounds_exclude_offscreen_gutters_and_taskbar_at_fractional_scale() {
        let origin = Position { x: -2180, y: 770 };
        let work_area = Rect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        };
        assert_eq!(
            visible_menu_bounds(origin, tauri::PhysicalSize::new(870, 520), 1.25, work_area),
            Some(Rect {
                x: 208.0,
                y: 0.0,
                width: 488.0,
                height: 216.0
            })
        );
        assert_eq!(
            visible_menu_bounds(
                Position { x: 40, y: 770 },
                tauri::PhysicalSize::new(870, 520),
                1.25,
                work_area
            ),
            None
        );
    }
}
