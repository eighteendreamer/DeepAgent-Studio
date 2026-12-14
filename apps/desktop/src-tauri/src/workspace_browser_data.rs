use super::*;
use crate::desktop_preferences::{read, require_desktop, write};
use serde::Serialize;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::webview::DownloadEvent;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
use BrowserAccessRule::*;

fn root() -> Result<PathBuf, String> {
    Ok(crate::data_root::resolve_data_root()
        .map_err(|e| e.to_string())?
        .join("workspace-browser"))
}
// Wry writes this shared profile flag on every WebView creation.
pub(super) static PROFILE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[derive(Default, Deserialize, Serialize)]
pub(super) struct FillPreferences {
    pub(super) autofill: bool,
    password_autosave: bool,
}

pub(super) fn fill_preferences() -> Result<FillPreferences, String> {
    read(&root()?.join("fill-preferences.json"))
}

pub(super) fn profile() -> Result<PathBuf, String> {
    let dir = root()?.join("profile-v1");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[derive(Serialize, Deserialize, Clone)]
struct Record {
    id: String,
    time: u64,
    url: String,
    status: String,
    path: Option<PathBuf>,
}

static LOCK: Mutex<()> = Mutex::new(());
fn records<T>(edit: impl FnOnce(&mut Vec<Record>) -> T, save: bool) -> Result<T, String> {
    let _guard = LOCK.lock().map_err(|e| e.to_string())?;
    let file = root()?.join("activity-v1.json");
    let mut entries: Vec<Record> = read(&file)?;
    let result = edit(&mut entries);
    if save {
        write(&file, &entries)?;
    }
    Ok(result)
}
fn remember(url: &Url, status: &str, path: Option<PathBuf>) -> Result<(), String> {
    let mut safe = url.clone();
    safe.set_query(None);
    safe.set_fragment(None);
    if !is_page(&safe) || safe.as_str().len() > 4096 {
        return Err("Invalid browser activity URL".into());
    }
    records(
        |rows| {
            rows.insert(
                0,
                Record {
                    id: EventId::new().to_string(),
                    time: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                    url: safe.into(),
                    status: status.into(),
                    path,
                },
            );
            rows.truncate(3000);
        },
        true,
    )
}

pub(super) fn visit(url: &Url) {
    if let Err(e) = remember(url, "visit", None) {
        eprintln!("Browser history write failed: {e}");
    }
}

pub(super) fn history(app: &tauri::AppHandle, query: &str) -> Result<Value, String> {
    let prefs = browser_preferences(app)?;
    let q = query.trim().to_lowercase();
    if q.is_empty()
        || q.len() > 128
        || prefs.policy.history_access == Block
        || !prefs.policy.ai_enabled
    {
        return Err("Browser history search unavailable".into());
    }
    records(
        |rows| {
            let results: Vec<_> = rows
                .iter()
                .filter(|r| r.status == "visit" && r.url.to_lowercase().contains(&q))
                .filter_map(|r| {
                    let url = page_url(&r.url).ok()?;
                    check_navigation(app, &prefs.browser, &url).ok()?;
                    (prefs.policy.access(&url.origin().ascii_serialization()) == Allow)
                        .then(|| json!({"url":url,"time":r.time}))
                })
                .take(20)
                .collect();
            json!({"action":"history","results":results})
        },
        false,
    )
}

#[tauri::command]
pub(crate) fn browser_device_status(caller: Webview) -> Result<Value, String> {
    require_desktop(&caller)?;
    #[cfg(windows)]
    return Ok(platform::device_status());
    #[cfg(not(windows))]
    Ok(Value::Null)
}

#[tauri::command]
pub(crate) fn browser_records(caller: Webview) -> Result<Value, String> {
    require_desktop(&caller)?;
    let downloads = caller.app_handle().path().download_dir().ok();
    let configured = browser_preferences(caller.app_handle())?
        .policy
        .download_dir;
    let available = configured
        .as_ref()
        .or(downloads.as_ref())
        .is_some_and(|dir| dir.is_dir());
    let rows = records(|rows| std::mem::take(rows), false)?;
    Ok(
        json!({"rows":rows,"directory":downloads,"directoryAvailable":available,"clearProfile":cfg!(windows)}),
    )
}

pub(super) fn download(view: Webview, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            let result = choose_download(&view, &url, destination);
            match result {
                Ok(path) => {
                    if remember(&url, "active", Some(path.clone())).is_err() {
                        return false;
                    }
                    *destination = path;
                    true
                }
                Err(status) => {
                    let _ = remember(&url, status, None);
                    false
                }
            }
        }
        DownloadEvent::Finished {
            mut url,
            path,
            success,
        } => {
            url.set_query(None);
            url.set_fragment(None);
            let _ = records(
                |rows| {
                    if let Some(r) = rows.iter_mut().find(|r| {
                        r.status == "active"
                            && r.url == url.as_str()
                            && (path.is_none() || path == r.path)
                    }) {
                        r.status = if success { "completed" } else { "failed" }.into();
                    }
                },
                true,
            );
            true
        }
        _ => false,
    }
}

fn choose_download(
    view: &Webview,
    url: &Url,
    suggested: &std::path::Path,
) -> Result<PathBuf, &'static str> {
    let app = view.app_handle();
    let prefs = browser_preferences(app).map_err(|_| "failed")?;
    check_navigation(app, &prefs.browser, url).map_err(|_| "blocked")?;
    let current = view.url().map_err(|_| "failed")?;
    let source = current.origin().ascii_serialization();
    let origin = url.origin().ascii_serialization();
    let rule = |s: &str| {
        prefs
            .policy
            .downloads
            .get(s)
            .copied()
            .unwrap_or(prefs.policy.default_download)
    };
    let owner = app.state::<WorkspaceBrowser>();
    let allowed = || {
        owner.tabs.lock().is_ok_and(|tabs| {
            tabs.get(view.label()).is_some_and(|tab| {
                tab.visible && tab.ai_navigation.lock().is_ok_and(|g| g.is_none())
            })
        })
    };
    if check_navigation(app, &prefs.browser, &current).is_err()
        || !is_page(&current)
        || !is_page(url)
        || rule(&origin) == Block
        || rule(&source) == Block
        || !allowed()
    {
        return Err("blocked");
    }
    if (rule(&origin) == Ask || rule(&source) == Ask || origin != source)
        && !app
            .dialog()
            .message(format!("允许从 {origin} 下载文件吗？"))
            .buttons(MessageDialogButtons::OkCancel)
            .blocking_show()
    {
        return Err("cancelled");
    }
    let dir = prefs
        .policy
        .download_dir
        .or_else(|| app.path().download_dir().ok())
        .ok_or("failed")?;
    let file = suggested
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("failed")?;
    if !dir.is_dir() || file.contains([':', '/', '\\']) {
        return Err("failed");
    }
    let auto = dir.join(file);
    let selected = if prefs.policy.ask_destination || auto.exists() {
        app.dialog()
            .file()
            .set_directory(dir)
            .set_file_name(file)
            .blocking_save_file()
            .ok_or("cancelled")?
            .into_path()
            .map_err(|_| "failed")?
    } else {
        auto
    };
    if !allowed()
        || view.url().ok() != Some(current)
        || browser_preferences(app)
            .map_err(|_| "failed")?
            .policy
            .revision
            != prefs.policy.revision
    {
        return Err("blocked");
    }
    if selected.exists()
        || !selected.is_absolute()
        || !selected.parent().is_some_and(|p| p.is_dir())
    {
        return Err("failed");
    }
    Ok(selected)
}

#[tauri::command]
pub(crate) async fn browser_annotation(
    caller: Webview,
    browser: State<'_, WorkspaceBrowser>,
    id: String,
    validate: Option<String>,
) -> Result<Value, String> {
    require_desktop(&caller)?;
    let view = browser.view(&caller, &id)?;
    let check = || {
        let prefs = browser_preferences(caller.app_handle())?;
        let url = view.url().map_err(|e| e.to_string())?;
        check_navigation(caller.app_handle(), &prefs.browser, &url)?;
        let tabs = browser.tabs.lock().map_err(|e| e.to_string())?;
        let tab = tabs.get(&id).ok_or("Browser closed")?;
        if !is_page(&url)
            || (!tab.visible && validate.is_none())
            || !prefs.browser.screenshots_enabled
        {
            return Err("Browser screenshots disabled".to_string());
        }
        Ok(format!(
            "{}:{}:{}:{}",
            id, tab.document, prefs.policy.revision, url
        ))
    };
    let stamp = check()?;
    if let Some(prior) = validate.as_ref() {
        return if prior == &stamp {
            Ok(json!(true))
        } else {
            Err("Page changed".into())
        };
    }
    let image = capture::viewport_png(&view)
        .await
        .map_err(|e| e.to_string())?;
    if check()? != stamp {
        return Err("Page changed".into());
    }
    Ok(json!({"image":image,"stamp":stamp}))
}

#[tauri::command]
pub(crate) async fn browser_clear(
    caller: Webview,
    kind: String,
    since: u64,
    id: Option<String>,
) -> Result<(), String> {
    require_desktop(&caller)?;
    match kind.as_str() {
        "history" | "downloads" => records(
            |rows| {
                rows.retain(|r| {
                    (kind == "history") != (r.status == "visit")
                        || r.time < since
                        || id.as_ref().is_some_and(|key| *key != r.id)
                })
            },
            true,
        ),
        "sites" | "cache" => clear_profile(&caller, kind == "sites").await,
        _ => Err("Unknown browser data category".into()),
    }
}
#[tauri::command]
pub(crate) fn browser_webmcp_permitted(caller: Webview) -> Result<bool, String> {
    require_desktop(&caller)?;
    Ok(BrowserPolicy::webmcp_permitted())
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ProfileAction {
    Read {},
    PasswordAutosave { enabled: bool },
    Autofill { enabled: bool },
    Install { english: bool },
    Toggle { id: String, enabled: bool },
    Remove { id: String },
}

#[tauri::command]
pub(crate) async fn browser_profile(
    caller: Webview,
    request: ProfileAction,
) -> Result<Value, String> {
    require_desktop(&caller)?;
    #[cfg(windows)]
    return platform::manage(&caller, request).await;
    #[cfg(not(windows))]
    {
        let _ = request;
        Ok(Value::Null)
    }
}

#[cfg(not(windows))]
async fn clear_profile(_: &Webview, _: bool) -> Result<(), String> {
    Err("Profile clearing unavailable".into())
}
#[cfg(not(windows))]
pub(super) async fn initialize(_: &Webview) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
#[path = "workspace_browser_windows.rs"]
mod platform;
#[cfg(windows)]
pub(super) use platform::{clear_profile, initialize};
