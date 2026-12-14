use super::*;
use webview2_com::{
    take_pwstr, ClearBrowsingDataCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    PermissionRequestedEventHandler,
};
use windows::{
    core::{Interface, PWSTR},
    Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass},
};

// Query the OS without opening a device or prompting for permission.
pub(super) fn device_status() -> Value {
    let status = |class| match DeviceAccessInformation::CreateFromDeviceClass(class)
        .and_then(|info| info.CurrentStatus())
    {
        Ok(DeviceAccessStatus::DeniedBySystem | DeviceAccessStatus::DeniedByUser) => "denied",
        Ok(DeviceAccessStatus::Allowed) => "allowed",
        _ => "unknown",
    };
    json!({
        "cameras": status(DeviceClass::VideoCapture),
        "microphones": status(DeviceClass::AudioCapture)
    })
}

pub(crate) async fn initialize(view: &Webview) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let app = view.app_handle().clone();
    let id = view.label().to_string();
    let password_autosave = fill_preferences()?.password_autosave;
    view.with_webview(move |handle| {
        // COM interfaces stay on the WebView UI thread. Never persist device grants in Chromium.
        let result = unsafe {
            handle.controller().CoreWebView2().and_then(|core| {
                if let Ok(profile) = core
                    .cast::<ICoreWebView2_13>()
                    .and_then(|v| v.Profile())
                    .and_then(|p| p.cast::<ICoreWebView2Profile6>())
                {
                    profile.SetIsPasswordAutosaveEnabled(password_autosave)?;
                }
                let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    if kind != COREWEBVIEW2_PERMISSION_KIND_CAMERA
                        && kind != COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                    {
                        return Ok(());
                    }
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?
                        .SetSavesInProfile(false)?;
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let Ok(url) = page_url(&take_pwstr(uri)) else {
                        return Ok(());
                    };
                    let Ok(prefs) = browser_preferences(&app) else {
                        return Ok(());
                    };
                    let Some(view) = app.get_webview(&id) else {
                        return Ok(());
                    };
                    if !view.url().is_ok_and(|u| u.origin() == url.origin())
                        || check_navigation(&app, &prefs.browser, &url).is_err()
                    {
                        return Ok(());
                    }
                    let origin = url.origin().ascii_serialization();
                    let rules = if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
                        &prefs.policy.cameras
                    } else {
                        &prefs.policy.microphones
                    };
                    match rules.get(&origin).copied().unwrap_or(Ask) {
                        Allow => args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?,
                        Ask => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DEFAULT)?,
                        Block => {}
                    }
                    Ok(())
                }));
                core.add_PermissionRequested(&handler, &mut 0)
            })
        };
        let _ = tx.send(result.map_err(|e| e.to_string()));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}

async fn identity(view: &Webview) -> Result<PathBuf, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    view.with_webview(move |handle| {
        // ProfilePath returns a COM-owned string transferred to the caller.
        let result = unsafe {
            handle.controller().CoreWebView2().and_then(|core| {
                let mut path = PWSTR::null();
                core.cast::<ICoreWebView2_13>()?
                    .Profile()?
                    .ProfilePath(&mut path)?;
                Ok(PathBuf::from(take_pwstr(path)))
            })
        };
        let _ = tx.send(result.map_err(|e| e.to_string()));
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|e| e.to_string())??
        .canonicalize()
        .map_err(|e| e.to_string())
}

#[path = "workspace_browser_profile.rs"]
mod preferences;
pub(super) use preferences::manage;

struct ProfileView(Webview);
impl Drop for ProfileView {
    fn drop(&mut self) {
        let _ = self.0.close();
    }
}

async fn isolated_profile(caller: &Webview) -> Result<ProfileView, String> {
    let dir = profile()?;
    let parent = identity(caller).await?;
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    if parent.starts_with(&root) {
        return Err("Browser profile is shared".into());
    }
    let window = caller.window();
    let builder = tauri::webview::WebviewBuilder::new(
        format!("browser-clean-{}", EventId::new()),
        WebviewUrl::External(Url::parse("about:blank").unwrap()),
    )
    .devtools(false)
    .browser_extensions_enabled(true)
    .general_autofill_enabled(fill_preferences()?.autofill)
    .data_directory(dir);
    let temp = tauri::async_runtime::spawn_blocking(move || {
        window.add_child(
            builder,
            LogicalPosition::new(-100., -100.),
            LogicalSize::new(1., 1.),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let temp = ProfileView(temp);
    let child = identity(&temp.0).await?;
    if child == parent || !child.starts_with(&root) {
        return Err("Browser profile isolation could not be verified".into());
    }
    Ok(temp)
}

pub(crate) async fn clear_profile(caller: &Webview, sites: bool) -> Result<(), String> {
    let _lock = PROFILE_LOCK.lock().await;
    let temp = isolated_profile(caller).await?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    temp.0
        .with_webview(move |handle| {
            let sender = Arc::new(Mutex::new(Some(tx)));
            let reply = sender.clone();
            let callback = ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
                if let Some(tx) = reply.lock().unwrap().take() {
                    let _ = tx.send(status.map_err(|e| e.to_string()));
                }
                Ok(())
            }));
            let kind = if sites {
                COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE
            } else {
                COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE
            };
            // Clear only the selected kind in the verified profile.
            let result = unsafe {
                handle.controller().CoreWebView2().and_then(|core| {
                    core.cast::<ICoreWebView2_13>()?
                        .Profile()?
                        .cast::<ICoreWebView2Profile2>()?
                        .ClearBrowsingData(kind, &callback)
                })
            };
            if let Err(e) = result {
                if let Some(tx) = sender.lock().unwrap().take() {
                    let _ = tx.send(Err(e.to_string()));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(45), rx)
        .await
        .map_err(|_| "Browser cleanup timed out")?
        .map_err(|e| e.to_string())?
}
