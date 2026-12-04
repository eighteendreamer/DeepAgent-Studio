use super::*;
use deepagent_app_core::settings::{ComposerSettings, ComposerSettingsPatch};

#[cfg(test)]
#[path = "composer_persistence_tests.rs"]
mod persistence_tests;

#[derive(serde::Serialize)]
pub(super) struct ComposerBaseline {
    protocol_version: u32,
    preferences: ComposerSettings,
}

#[tauri::command]
pub(super) async fn composer_initialize(
    state: State<'_, AppState>,
) -> Result<ComposerBaseline, String> {
    let settings = state.settings.clone();
    run_blocking(move || {
        settings
            .composer_settings()
            .map(|preferences| ComposerBaseline {
                protocol_version: 1,
                preferences,
            })
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub(super) async fn get_composer_settings(
    state: State<'_, AppState>,
) -> Result<ComposerSettings, String> {
    let settings = state.settings.clone();
    run_blocking(move || settings.composer_settings().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub(super) async fn update_composer_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    patch: ComposerSettingsPatch,
) -> Result<ComposerSettings, String> {
    let settings = state.settings.clone();
    let saved = run_blocking(move || {
        settings
            .update_composer_settings(patch)
            .map_err(|e| e.to_string())
    })
    .await?;
    if let Err(error) = app.emit("composer://settings", &saved) {
        eprintln!("composer settings notification failed: {error}");
    }
    Ok(saved)
}
