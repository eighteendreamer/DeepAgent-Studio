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
) -> Result<ComputerStatus, String> {
    let gate = ChannelApprovalGate::new(
        state.chat.pending_approvals(),
        Arc::new(move |request| {
            let _ = app.emit("computer:approval", request);
        }),
    );
    state
        .computer_control
        .authorize(executable, control, &gate)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) async fn computer_revoke(state: State<'_, AppState>) -> Result<ComputerStatus, String> {
    state
        .computer_control
        .revoke()
        .await
        .map_err(|e| e.to_string())
}
