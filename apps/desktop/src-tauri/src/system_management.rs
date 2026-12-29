use super::{run_blocking, AppState};
use deepagent_app_core::NewRuntimeLogEntry;
use serde_json::{json, Value};
use tauri::State;

fn trace(state: &AppState, operation: &'static str, status: &'static str) {
    let _ = state.runtime_logs.append(
        NewRuntimeLogEntry::info("system_management", operation)
            .with_data(json!({"status": status})),
    );
}

fn managed_inventory(
    skills: Vec<Value>,
    plugins: Vec<Value>,
    resources: Vec<Value>,
    models: Vec<Value>,
) -> Value {
    json!({
        "skills": skills,
        "plugins": plugins,
        "resources": resources,
        "models": models,
    })
}

#[tauri::command]
pub async fn system_management_backup_list(state: State<'_, AppState>) -> Result<Value, String> {
    trace(&state, "backup_list", "started");
    let settings = state.settings.clone();
    let mcp = state.mcp.clone();
    let result = run_blocking(move || {
        settings
            .desktop_recovery_points(&mcp)
            .map_err(|error| error.to_string())
    })
    .await;
    trace(
        &state,
        "backup_list",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[tauri::command]
pub async fn system_management_backup_create(state: State<'_, AppState>) -> Result<Value, String> {
    trace(&state, "backup_create", "started");
    let settings = state.settings.clone();
    let mcp = state.mcp.clone();
    let skills = state.skills.clone();
    let plugins = state.plugins.clone();
    let runtime = state.runtime.clone();
    let roots = state.inventory_roots.clone();
    let logs = state.runtime_logs.clone();
    let db = state
        .service
        .lock()
        .map_err(|error| error.to_string())?
        .shared_database();
    let result = run_blocking(move || {
        // Refresh the diagnostic projection only on explicit backup. A
        // directory error must not prevent backing up unrelated settings.
        let inventory = deepagent_app_core::ManagedFileInventory::new(db.clone());
        for (category, root) in &roots {
            if let Err(error) = inventory.refresh(category, root) {
                let _ = logs.append(
                    NewRuntimeLogEntry::info("persistence", "managed_file_inventory_failed")
                        .with_source("desktop-tauri")
                        .with_message(format!(
                            "inventory refresh failed for '{category}': {error}"
                        )),
                );
            }
        }
        let skills = skills
            .lock()
            .map_err(|error| error.to_string())?
            .list()
            .into_iter()
            .map(|skill| json!({"id": skill.id, "version": skill.version, "origin": skill.origin}))
            .collect();
        let plugins = plugins
            .list_summaries()
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|plugin| plugin.installed)
            .map(|plugin| json!({"id": plugin.id, "enabled": plugin.enabled}))
            .collect();
        let resources = runtime
            .inspect_managed_resources()
            .map_err(|error| error.to_string())?;
        let models = db
            .active_harness_models()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|(provider, model)| {
                json!({
                    "provider": provider.id,
                    "model": model.model_name,
                    "protocol": model.protocol.unwrap_or(provider.protocol),
                })
            })
            .collect();
        settings
            .desktop_create_recovery_point(
                &mcp,
                managed_inventory(skills, plugins, resources, models),
            )
            .map_err(|error| error.to_string())
    })
    .await;
    trace(
        &state,
        "backup_create",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[tauri::command]
pub async fn system_management_backup_validate(
    state: State<'_, AppState>,
    backup_id: String,
) -> Result<Value, String> {
    trace(&state, "backup_validate", "started");
    let settings = state.settings.clone();
    let mcp = state.mcp.clone();
    let result = run_blocking(move || {
        settings
            .desktop_validate_recovery_point(&mcp, &backup_id)
            .map_err(|error| error.to_string())
    })
    .await;
    trace(
        &state,
        "backup_validate",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[tauri::command]
pub async fn system_management_backup_restore(
    state: State<'_, AppState>,
    backup_id: String,
) -> Result<Value, String> {
    trace(&state, "backup_restore", "started");
    let settings = state.settings.clone();
    let mcp = state.mcp.clone();
    let result = run_blocking(move || {
        settings
            .desktop_restore_recovery_point(&mcp, &backup_id, json!({}))
            .map_err(|error| error.to_string())
    })
    .await;
    trace(
        &state,
        "backup_restore",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[cfg(test)]
mod tests {
    use super::managed_inventory;
    use serde_json::json;

    #[test]
    fn recovery_inventory_keeps_all_managed_categories() {
        let inventory = managed_inventory(
            vec![json!({"id":"skill-a"})],
            vec![json!({"id":"plugin-a"})],
            vec![json!({"id":"node-24"})],
            vec![json!({"provider":"deepseek","model":"v4"})],
        );
        assert_eq!(inventory["skills"][0]["id"], "skill-a");
        assert_eq!(inventory["plugins"][0]["id"], "plugin-a");
        assert_eq!(inventory["resources"][0]["id"], "node-24");
        assert_eq!(inventory["models"][0]["model"], "v4");
    }
}
