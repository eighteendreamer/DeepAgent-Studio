use super::{run_blocking, AppState, RuntimeProgressDto};
use deepagent_app_core::runtime_service::{workspace_tools::WorkspaceTools, ProgressFn};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub(super) fn changed(state: &AppState) {
    state.plugins.workspace_tools_changed();
    state.mcp.start_preparation();
}

pub(super) fn progress(app: AppHandle, id: String) -> Arc<ProgressFn> {
    Arc::new(move |downloaded, total| {
        let _ = app.emit(
            "runtime:progress",
            RuntimeProgressDto {
                id: id.clone(),
                downloaded,
                total,
                phase: "downloading".into(),
            },
        );
    })
}

async fn inspect(state: State<'_, AppState>, deep: bool) -> Result<WorkspaceTools, String> {
    let runtime = state.runtime.clone();
    let projects = state.projects.clone();
    let plugins = state.plugins.clone();
    let skills = state.skills.clone();
    let mcp = state.mcp.clone();
    run_blocking(move || {
        let project = projects
            .active()
            .map_err(|e| e.to_string())?
            .map(std::path::PathBuf::from);
        let mut report = runtime.workspace_tools(project.as_deref(), deep);
        if deep {
            let scripts = skills
                .lock()
                .map_err(|e| e.to_string())?
                .workspace_scripts();
            let servers = mcp.list().map_err(|e| e.to_string())?;
            report.dependents = plugins.workspace_dependents(&servers, &scripts).ok();
        }
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn workspace_tools_status(state: State<'_, AppState>) -> Result<WorkspaceTools, String> {
    inspect(state, false).await
}

#[tauri::command]
pub async fn workspace_tools_diagnose(
    state: State<'_, AppState>,
) -> Result<WorkspaceTools, String> {
    inspect(state, true).await
}

#[tauri::command]
pub async fn workspace_tools_set_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    let runtime = state.runtime.clone();
    let settings = state.settings.clone();
    run_blocking(move || {
        runtime
            .update_workspace_tools(&settings, enabled)
            .map_err(|e| e.to_string())
    })
    .await?;
    changed(&state);
    Ok(())
}

async fn maintain(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    reinstall: bool,
) -> Result<(), String> {
    if !super::list_active_runs(state.clone()).await?.is_empty() {
        return Err("workspace_tools_busy".into());
    }
    let progress = progress(app, id.clone());
    let runtime = state.runtime.clone();
    let handle = tokio::runtime::Handle::current();
    run_blocking(move || {
        handle
            .block_on(runtime.maintain_workspace_tool(&id, reinstall, progress))
            .map_err(|e| e.to_string())
    })
    .await?;
    changed(&state);
    Ok(())
}

#[tauri::command]
pub async fn workspace_tools_repair(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    maintain(app, state, id, false).await
}

#[tauri::command]
pub async fn workspace_tools_reinstall(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    maintain(app, state, id, true).await
}
