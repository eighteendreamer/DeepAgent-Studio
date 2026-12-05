use crate::{run_blocking, AppState};
use deepagent_app_core::git_service::{GitConnectionSettingsDto, GitCredentialUpdateDto};
use tauri::State;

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
