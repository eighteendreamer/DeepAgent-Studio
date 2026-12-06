use crate::{run_blocking, AppState};
use deepagent_app_core::git_service::{GitConnectionSettingsDto, GitCredentialUpdateDto};
use tauri::{Emitter, State};

#[tauri::command]
pub(crate) async fn git_preferences(
    state: State<'_, AppState>,
) -> Result<Option<deepagent_app_core::settings::GitPreferences>, String> {
    let settings = state.settings.clone();
    run_blocking(move || settings.stored_git_preferences().map_err(|e| e.to_string())).await
}
#[tauri::command]
pub(crate) async fn git_preferences_save(
    state: State<'_, AppState>,
    preferences: deepagent_app_core::settings::GitPreferences,
) -> Result<deepagent_app_core::settings::GitPreferences, String> {
    let settings = state.settings.clone();
    run_blocking(move || {
        settings
            .save_git_preferences(preferences)
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_local_identity(
) -> Result<deepagent_app_core::settings::LocalGitIdentity, String> {
    run_blocking(|| deepagent_app_core::settings::local_git_identity().map_err(|e| e.to_string()))
        .await
}
#[tauri::command]
pub(crate) async fn git_identity_sync(
    state: State<'_, AppState>,
    expected: deepagent_app_core::settings::LocalGitIdentity,
    desired: deepagent_app_core::settings::GitIdentity,
) -> Result<(), String> {
    let settings = state.settings.clone();
    run_blocking(move || {
        settings
            .sync_git_identity(expected, desired)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn git_integration_validate(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    id: String,
    reviewed_revision: String,
    run_id: String,
) -> Result<deepagent_app_core::git_integration::IntegrationEntry, String> {
    let event_app = app.clone();
    let approval_app = app.clone();
    let event_run = run_id.clone();
    let approval_run = run_id.clone();
    let notifier = state.run_events.clone();
    let result = state
        .chat
        .validate_git_integration(
            std::path::Path::new(&path),
            &id,
            &reviewed_revision,
            &run_id,
            move |payload| {
                let _ = event_app.emit(
                    "chat://event",
                    crate::RunEventEnvelope {
                        run_id: event_run.clone(),
                        payload,
                    },
                );
                notifier.bump();
            },
            move |payload| {
                let _ = approval_app.emit(
                    "chat://approval",
                    crate::RunEventEnvelope {
                        run_id: approval_run.clone(),
                        payload,
                    },
                );
            },
        )
        .await;
    state.run_events.bump();
    // Finalization and completion notifications use the same persisted run,
    // including failed checks and cancellation; no synthetic success event.
    if let Ok(events) = state.chat.run_events(&run_id, None) {
        if events
            .iter()
            .any(|event| event.event_type == "run_terminal")
        {
            let session_id = events
                .iter()
                .find(|event| event.event_type == "session_registered")
                .and_then(|event| event.data.get("session_id"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            let (cancelled, error) = crate::run_terminal_outcome(&state.chat, &run_id);
            let _ = app.emit(
                "session://completed",
                crate::SessionCompletedPayload {
                    run_id,
                    session_id,
                    status: if cancelled {
                        "cancelled"
                    } else if error.is_some() {
                        "failed"
                    } else {
                        "completed"
                    }
                    .into(),
                    error,
                },
            );
        }
    }
    result.map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn git_initialize_repository(
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || git.initialize_repository(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub(crate) async fn git_integration_list(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<deepagent_app_core::git_integration::IntegrationEntry>, String> {
    let git = state.git.clone();
    run_blocking(move || {
        git.integration_queue(&path)
            .and_then(|queue| queue.list())
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_integration_action(
    state: State<'_, AppState>,
    path: String,
    id: String,
    action: String,
    reviewed_revision: Option<String>,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || {
        let queue = git.integration_queue(&path).map_err(|e| e.to_string())?;
        match action.as_str() {
            "queue" => queue.enqueue("manual-review", &[id]).map(|_| ()),
            "prepare" => queue.prepare(&id).map(|_| ()),
            "accept" => queue
                .accept(
                    &id,
                    reviewed_revision
                        .as_deref()
                        .ok_or_else(|| "缺少审阅版本".to_owned())?,
                )
                .map(|_| ()),
            "reconcile" => queue.reconcile(&id).map(|_| ()),
            "abandon" => queue.abandon(&id),
            "cleanup" => queue.cleanup_candidate(&id),
            "archive" => queue.archive(&id),
            _ => return Err("未知合并操作".into()),
        }
        .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_recovery_status(
    state: State<'_, AppState>,
    path: String,
) -> Result<deepagent_app_core::git_service::GitRecoveryStatusDto, String> {
    let git = state.git.clone();
    run_blocking(move || git.recovery_status(&path).map_err(|e| e.to_string())).await
}
#[tauri::command]
pub(crate) async fn git_recovery_apply(
    state: State<'_, AppState>,
    path: String,
    name: Option<String>,
    action: String,
    revision: Option<String>,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || {
        if action == "checkout" {
            return git
                .recover_git_checkout(&path)
                .map(|_| ())
                .map_err(|e| e.to_string());
        }
        git.recover_git_worktree(
            &path,
            name.as_deref().ok_or_else(|| "缺少工作区名称".to_owned())?,
            &action,
            revision.as_deref().unwrap_or_default(),
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub(crate) async fn git_connection_settings(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitConnectionSettingsDto, String> {
    let git = state.git.clone();
    run_blocking(move || git.connection_settings(&path).map_err(|e| e.to_string())).await
}
#[tauri::command]
pub(crate) async fn git_identity_save(
    state: State<'_, AppState>,
    path: String,
    name: String,
    email: String,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || {
        git.set_repository_identity(&path, &name, &email)
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_credential_save(
    state: State<'_, AppState>,
    path: String,
    request: GitCredentialUpdateDto,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || {
        git.update_git_credential(&path, request)
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_credential_remove(
    state: State<'_, AppState>,
    path: String,
    remote: String,
    direction: String,
) -> Result<(), String> {
    let git = state.git.clone();
    run_blocking(move || {
        git.remove_git_credential(&path, &remote, &direction)
            .map_err(|e| e.to_string())
    })
    .await
}
#[tauri::command]
pub(crate) async fn git_ssh_host_inspect(
    state: State<'_, AppState>,
    path: String,
    remote: String,
    direction: String,
) -> Result<deepagent_app_core::git_service::GitSshHostInfoDto, String> {
    let git = state.git.clone();
    run_blocking(move || {
        git.inspect_git_ssh_host(&path, &remote, &direction)
            .map_err(|e| e.to_string())
    })
    .await
}
