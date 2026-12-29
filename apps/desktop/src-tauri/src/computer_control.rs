//! Settings bridge only. Model actions remain in the Kernel's ToolRegistry.
use super::*;
use deepagent_app_core::{approval_bridge::ChannelApprovalGate, computer_control::ComputerStatus};

#[tauri::command]
pub(super) fn computer_status(state: State<'_, AppState>) -> ComputerStatus {
    state.computer_control.status()
}

#[tauri::command]
pub(super) async fn computer_refresh(state: State<'_, AppState>) -> Result<ComputerStatus, String> {
    state
        .computer_control
        .refresh()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) async fn computer_authorize(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    executable: String,
    control: bool,
    origins: Option<Vec<String>>,
    scope: Option<String>,
) -> Result<ComputerStatus, String> {
    let gate = ChannelApprovalGate::new(
        state.chat.pending_approvals(),
        Arc::new(move |request| {
            let _ = app.emit("computer:approval", request);
        }),
    );
    match scope.as_deref() {
        Some("all_applications_foreground")
            if origins.is_none() && executable.is_empty() && control =>
        {
            return state
                .computer_control
                .authorize_foreground_all_applications(&gate)
                .await
                .map_err(|e| e.to_string());
        }
        Some("all_applications") if origins.is_none() && executable.is_empty() => {
            return state
                .computer_control
                .authorize_all_applications(control, &gate)
                .await
                .map_err(|e| e.to_string());
        }
        None => {}
        Some(_) => return Err("invalid computer authorization scope or conflicting target".into()),
    }
    match origins {
        Some(origins) => {
            state
                .computer_control
                .authorize_browser(executable, origins, control, &gate)
                .await
                .map_err(|e| e.to_string())?;
            Ok(state.computer_control.status())
        }
        None => state
            .computer_control
            .authorize(executable, control, &gate)
            .await
            .map_err(|e| e.to_string()),
    }
}

#[tauri::command]
pub(super) async fn computer_revoke(
    state: State<'_, AppState>,
    scope: Option<String>,
) -> Result<ComputerStatus, String> {
    match scope.as_deref() {
        Some("browser") => state.computer_control.revoke_browser().await,
        Some("desktop") => state.computer_control.revoke_desktop().await,
        None => state.computer_control.revoke().await,
        Some(_) => return Err("unsupported computer authorization scope".into()),
    }
    .map_err(|e| e.to_string())
}
