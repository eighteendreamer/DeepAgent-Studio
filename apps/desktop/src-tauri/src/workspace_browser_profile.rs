use super::*;
use webview2_com::{
    BrowserExtensionEnableCompletedHandler, BrowserExtensionRemoveCompletedHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::{BOOL, HSTRING};

type Reply = tokio::sync::oneshot::Sender<Result<Value, String>>;

// Only the native picker can provide the path. No path is accepted over IPC.
fn choose_extension(caller: &Webview, english: bool) -> Result<Option<PathBuf>, String> {
    let Some(folder) = caller.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = folder.into_path().map_err(|e| e.to_string())?;
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || !path.join("manifest.json").is_file()
    {
        return Err(if english {
            "Select a local folder containing manifest.json"
        } else {
            "请选择含 manifest.json 的本地扩展目录"
        }
        .into());
    }
    let warning = if english {
        "Install this unpacked extension? It will run immediately, may read and change pages, and will stay installed. Only continue if you trust this folder."
    } else {
        "安装此解压扩展？它将立即运行，可能读取和修改网页，并在重启后继续生效。请仅安装来自可信目录的扩展。"
    };
    Ok(caller
        .dialog()
        .message(format!("{warning}\n\n{}", path.display()))
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
        .then_some(path))
}

pub(crate) async fn manage(caller: &Webview, request: ProfileAction) -> Result<Value, String> {
    let folder = match &request {
        ProfileAction::Install { english } => choose_extension(caller, *english)?,
        _ => None,
    };
    // Do not let a late snapshot race a mutation in another settings window.
    let _lock = PROFILE_LOCK.lock().await;
    let temp = isolated_profile(caller).await?;
    if let ProfileAction::Autofill { enabled } | ProfileAction::PasswordAutosave { enabled } =
        request
    {
        let file = root()?.join("fill-preferences.json");
        let mut next = fill_preferences()?;
        let old = fill_preferences()?;
        if matches!(request, ProfileAction::Autofill { .. }) {
            next.autofill = enabled;
        } else {
            next.password_autosave = enabled;
        }
        write(&file, &next)?;
        if let Err(error) = operate(&temp.0, request, None).await {
            write(&file, &old)?;
            return Err(error);
        }
    } else if !matches!(request, ProfileAction::Read {}) {
        operate(&temp.0, request, folder).await?;
    }
    operate(&temp.0, ProfileAction::Read {}, None).await
}

async fn operate(
    view: &Webview,
    request: ProfileAction,
    folder: Option<PathBuf>,
) -> Result<Value, String> {
    let password_autosave = fill_preferences()?.password_autosave;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (started, ready) = tokio::sync::oneshot::channel();
    view.with_webview(move |handle| {
        // All COM objects, including extension handles, stay on the UI thread.
        let start = || unsafe {
            let profile = handle
                .controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_13>()?
                .Profile()?;
            let mut version = PWSTR::null();
            handle.environment().BrowserVersionString(&mut version)?;
            let version = take_pwstr(version);
            match request {
                ProfileAction::PasswordAutosave { enabled } => {
                    profile
                        .cast::<ICoreWebView2Profile6>()?
                        .SetIsPasswordAutosaveEnabled(enabled)?;
                    let _ = tx.send(Ok(Value::Null));
                }
                ProfileAction::Autofill { enabled } => {
                    profile
                        .cast::<ICoreWebView2Profile6>()?
                        .SetIsGeneralAutofillEnabled(enabled)?;
                    let _ = tx.send(Ok(Value::Null));
                }
                ProfileAction::Install { .. } => {
                    if let Some(path) = folder {
                        let callback = ProfileAddBrowserExtensionCompletedHandler::create(
                            Box::new(move |status, _| {
                                let _ =
                                    tx.send(status.map(|_| Value::Null).map_err(|e| e.to_string()));
                                Ok(())
                            }),
                        );
                        profile
                            .cast::<ICoreWebView2Profile7>()?
                            .AddBrowserExtension(&HSTRING::from(path.as_os_str()), &callback)?;
                    } else {
                        let _ = tx.send(Ok(Value::Null));
                    }
                }
                _ => {
                    let mut data = json!({"version":version,"extensions":null});
                    if let Ok(p) = profile.cast::<ICoreWebView2Profile6>() {
                        // WebView2 may reset this flag after the last view closes.
                        p.SetIsPasswordAutosaveEnabled(password_autosave)?;
                        let mut value = BOOL::default();
                        if p.IsPasswordAutosaveEnabled(&mut value).is_ok() {
                            data["password_autosave"] = json!(value.as_bool());
                        }
                        if p.IsGeneralAutofillEnabled(&mut value).is_ok() {
                            data["autofill"] = json!(value.as_bool());
                        }
                    }
                    match profile.cast::<ICoreWebView2Profile7>() {
                        Ok(p) => {
                            let callback = ProfileGetBrowserExtensionsCompletedHandler::create(
                                Box::new(move |status, list| {
                                    let result = status.map_err(|e| e.to_string()).and_then(|_| {
                                        let list = list.ok_or("Missing extension list")?;
                                        extensions(&list, &request, &mut data)
                                    });
                                    match result {
                                        Ok(Some(extension)) => {
                                            change_extension(extension, request, tx)
                                        }
                                        Ok(None) => {
                                            let _ = tx.send(Ok(data));
                                        }
                                        Err(_) if matches!(request, ProfileAction::Read {}) => {
                                            let _ = tx.send(Ok(data));
                                        }
                                        Err(error) => {
                                            let _ = tx.send(Err(error));
                                        }
                                    }
                                    Ok(())
                                }),
                            );
                            p.GetBrowserExtensions(&callback)?;
                        }
                        Err(_) if matches!(request, ProfileAction::Read {}) => {
                            let _ = tx.send(Ok(data));
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
            Ok::<_, windows::core::Error>(())
        };
        let _ = started.send(start().map_err(|e| e.to_string()));
    })
    .map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(30), async {
        ready.await.map_err(|e| e.to_string())??;
        rx.await.map_err(|e| e.to_string())?
    })
    .await
    .map_err(|_| "Browser profile operation timed out")?
}

fn extensions(
    list: &ICoreWebView2BrowserExtensionList,
    request: &ProfileAction,
    data: &mut Value,
) -> Result<Option<ICoreWebView2BrowserExtension>, String> {
    let mut entries = Vec::new();
    let mut count = 0;
    // The snapshot remains alive until the completion callback returns.
    unsafe {
        list.Count(&mut count).map_err(|e| e.to_string())?;
        for i in 0..count {
            let item = list.GetValueAtIndex(i).map_err(|e| e.to_string())?;
            let mut text = PWSTR::null();
            item.Id(&mut text).map_err(|e| e.to_string())?;
            let id = take_pwstr(text);
            // WebView2 includes its own PDF viewer and clipboard components.
            if matches!(
                id.as_str(),
                "mhjfbmdgcfjbbpaeojofohoefgiehjai" | "dgiklkfkllikcanfonkcabmbdfmgleag"
            ) {
                continue;
            }
            if let ProfileAction::Remove { id: target } | ProfileAction::Toggle { id: target, .. } =
                request
            {
                if *target == id {
                    return Ok(Some(item));
                }
                continue;
            }
            item.Name(&mut text).map_err(|e| e.to_string())?;
            let name = take_pwstr(text);
            let mut enabled = BOOL::default();
            item.IsEnabled(&mut enabled).map_err(|e| e.to_string())?;
            entries.push(json!({"name":name,"id":id,"enabled":enabled.as_bool()}));
        }
    }
    if !matches!(request, ProfileAction::Read {}) {
        return Err("Extension no longer installed".into());
    }
    data["extensions"] = json!(entries);
    Ok(None)
}

fn change_extension(item: ICoreWebView2BrowserExtension, request: ProfileAction, tx: Reply) {
    let mut sender = Some(tx);
    let complete = move |status: windows::core::Result<()>| {
        if let Some(tx) = sender.take() {
            let _ = tx.send(status.map(|_| Value::Null).map_err(|e| e.to_string()));
        }
        Ok(())
    };
    let sender = std::rc::Rc::new(std::cell::RefCell::new(complete));
    let reply = sender.clone();
    // Immediate errors do not fire the completion handler.
    let handler = Box::new(move |status| (reply.borrow_mut())(status));
    let result = unsafe {
        match request {
            ProfileAction::Toggle { enabled, .. } => item.Enable(
                enabled,
                &BrowserExtensionEnableCompletedHandler::create(handler),
            ),
            ProfileAction::Remove { .. } => {
                item.Remove(&BrowserExtensionRemoveCompletedHandler::create(handler))
            }
            _ => unreachable!(),
        }
    };
    if let Err(e) = result {
        let _ = (sender.borrow_mut())(Err(e));
    }
}
