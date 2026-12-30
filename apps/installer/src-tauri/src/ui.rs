#[cfg(windows)]
use crate::platform;
use crate::{InstallOptions, Progress, Scope};
#[cfg(unix)]
use backend as platform;
#[cfg(windows)]
#[path = "windows_setup.rs"]
mod backend;
#[cfg(unix)]
#[path = "unix_setup.rs"]
mod backend;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Installing,
    Options(InstallOptions),
    Ready(InstallOptions),
    Launching,
}
#[derive(Default)]
struct Installer {
    phase: Mutex<Phase>,
}
impl Installer {
    fn busy(&self) -> bool {
        self.phase
            .lock()
            .map_or(true, |p| matches!(*p, Phase::Installing | Phase::Launching))
    }
}

#[derive(Serialize)]
struct Environment {
    destination_error: Option<String>,
    platform: &'static str,
    arch: &'static str,
    scope: Scope,
    directory: String,
    available_bytes: u64,
    required_bytes: u64,
    webview_version: Option<String>,
    installed: Option<platform::InstalledVersion>,
    target_version: String,
    payload_available: bool,
}

#[tauri::command]
fn check_env(scope: Option<Scope>, directory: Option<String>) -> Result<Environment, String> {
    backend::check_env(scope, directory)
}

#[tauri::command]
async fn choose_directory(
    app: tauri::AppHandle,
    directory: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut picker = app.dialog().file();
        if let Ok(root) = platform::destination(&directory) {
            // On Unix the final component belongs to the app (a bundle on macOS).
            if let Some(parent) = root
                .ancestors()
                .skip(usize::from(cfg!(unix)))
                .find(|p| p.is_dir())
            {
                picker = picker.set_directory(parent);
            }
        }
        picker
            .set_title("选择 DeepAgent Studio 安装文件夹")
            .blocking_pick_folder()
            .map(|p| {
                let path = p.into_path().map_err(|e| e.to_string())?;
                platform::selected_directory(path)
                    .into_os_string()
                    .into_string()
                    .map_err(|_| "无法读取所选文件夹名称，请选择其他位置。".to_string())
            })
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

fn progress(app: &tauri::AppHandle, phase: &'static str, percent: u8, written: u64, total: u64) {
    if let Err(error) = app.emit(
        "install-progress",
        Progress {
            phase,
            percent,
            written_bytes: written,
            total_bytes: total,
        },
    ) {
        eprintln!("installer progress delivery failed: {error}");
    }
}

#[tauri::command]
async fn install(
    app: tauri::AppHandle,
    state: State<'_, Arc<Installer>>,
    mut options: InstallOptions,
) -> Result<(), String> {
    options.directory = platform::destination(&options.directory)?
        .to_string_lossy()
        .into_owned();
    let state = state.inner().clone();
    {
        let mut phase = state.phase.lock().map_err(|e| e.to_string())?;
        if !matches!(*phase, Phase::Idle) {
            return Err("安装已在进行或已完成，请勿重复执行".into());
        }
        *phase = Phase::Installing;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = backend::run_install(&app, &options);
        let mut phase = state.phase.lock().map_err(|e| e.to_string())?;
        *phase = if result.is_ok() {
            Phase::Options(options)
        } else {
            Phase::Idle
        };
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apply_options(
    app: tauri::AppHandle,
    state: State<'_, Arc<Installer>>,
) -> Result<(), String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Serialize option changes and exclude launch/close while they are in progress.
        let mut phase = state.phase.lock().map_err(|e| e.to_string())?;
        let Phase::Options(options) = &*phase else {
            return Err("安装与文件校验尚未完成".into());
        };
        let options = options.clone();
        let total = backend::apply(&app, &options)?;
        *phase = Phase::Ready(options);
        progress(&app, "complete", 100, total, total);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn launch_app(app: tauri::AppHandle, state: State<'_, Arc<Installer>>) -> Result<(), String> {
    let state = state.inner().clone();
    let options = {
        let mut phase = state.phase.lock().map_err(|e| e.to_string())?;
        let Phase::Ready(options) = &*phase else {
            return Err("安装尚未完成，不能启动主程序".into());
        };
        let options = options.clone();
        *phase = Phase::Launching;
        options
    };
    tauri::async_runtime::spawn_blocking(move || {
        let result = backend::launch(&options);
        if result.is_err() {
            *state.phase.lock().map_err(|e| e.to_string())? = Phase::Ready(options);
        } else {
            app.exit(0);
        }
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn close_installer(app: tauri::AppHandle, state: State<'_, Arc<Installer>>) -> Result<(), String> {
    if state.busy() {
        return Err("安装或启动尚在进行，暂时不能关闭".into());
    }
    app.exit(0);
    Ok(())
}

pub fn run() -> Result<(), String> {
    backend::run()
}
fn open_window() -> Result<(), String> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(Installer::default()))
        .invoke_handler(tauri::generate_handler![
            check_env,
            choose_directory,
            install,
            apply_options,
            launch_app,
            close_installer
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<Arc<Installer>>().busy() {
                    api.prevent_close();
                }
            }
        })
        .run(tauri::generate_context!())
        .map_err(|e| format!("安装界面启动失败：{e}"))
}
