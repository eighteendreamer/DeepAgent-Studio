//! Settings commands only; executing external agents is a later phase.
use super::*;
use deepagent_app_core::agent_cli::{AgentCliService, AgentCliStatus, CHANGED_EVENT, PLUGIN_ID};

#[tauri::command]
pub(super) async fn agent_cli_status(state: State<'_, AppState>) -> Result<AgentCliStatus, String> {
    let service = state.agent_cli.clone();
    run_blocking(move || service.snapshot().map_err(|error| error.to_string())).await
}

#[tauri::command]
pub(super) async fn agent_cli_refresh(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<AgentCliStatus, String> {
    let result = state
        .agent_cli
        .refresh()
        .await
        .map_err(|error| error.to_string());
    let _ = app.emit(CHANGED_EVENT, ());
    result
}

#[tauri::command]
pub(super) async fn agent_cli_set_enabled(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    id: String,
    enabled: bool,
) -> Result<AgentCliStatus, String> {
    let service = state.agent_cli.clone();
    let result = run_blocking(move || {
        service
            .set_enabled(&id, enabled)
            .map_err(|error| error.to_string())
    })
    .await?;
    let _ = app.emit(CHANGED_EVENT, ());
    Ok(result)
}

pub(super) fn start_refresh(service: Arc<AgentCliService>, app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let _ = app.emit(CHANGED_EVENT, ());
        match service.refresh().await {
            Ok(_) => {}
            Err(error) => eprintln!("agent CLI discovery did not complete: {error}"),
        }
        let _ = app.emit(CHANGED_EVENT, ());
    });
}

/// Reload/uninstall/dependency changes must also revoke previously issued query tools.
/// Read plugin files only on a management operation, never on the model hot path.
pub(super) async fn sync_active(
    service: Arc<AgentCliService>,
    plugins: Arc<PluginService>,
) -> Result<(), String> {
    run_blocking(move || match plugins.read(PLUGIN_ID) {
        Ok(plugin) => {
            service.set_active(plugin.is_some_and(|plugin| plugin.enabled));
            Ok(())
        }
        Err(error) => {
            service.set_active(false);
            Err(error.to_string())
        }
    })
    .await
}

pub(super) fn initialize(
    service: Arc<AgentCliService>,
    plugins: Arc<PluginService>,
    app: tauri::AppHandle,
) {
    tauri::async_runtime::spawn(async move {
        let enabled = run_blocking(move || {
            plugins
                .read(PLUGIN_ID)
                .map(|plugin| plugin.is_some_and(|plugin| plugin.enabled))
                .map_err(|error| error.to_string())
        })
        .await;
        match enabled {
            Ok(enabled) => {
                if service.initialize_active(enabled) && enabled {
                    start_refresh(service, app);
                }
            }
            Err(error) => eprintln!("agent CLI plugin state unavailable: {error}"),
        }
    });
}
