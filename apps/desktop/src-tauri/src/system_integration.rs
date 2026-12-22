use super::{run_blocking, AppState};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

const STARTUP_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_VALUE: &str = "DeepAgentStudio";

#[derive(Debug, Serialize, Clone)]
pub struct SystemIntegrationStatus {
    pub startup_enabled: bool,
    pub path_enabled: bool,
    pub path_entry: String,
    pub supported: bool,
}

fn executable_directory() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    executable
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot resolve application directory".into())
}

fn cli_directory() -> Result<PathBuf, String> {
    Ok(executable_directory()?)
}

#[cfg(windows)]
fn command_output(program: &str, args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;

    // Registry integration is a background operation. `reg.exe` is a console
    // subsystem executable, so Windows would otherwise flash a terminal for
    // every toggle click even though its output is captured below.
    std::process::Command::new(program)
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|error| format!("{program}: {error}"))
}

#[cfg(windows)]
fn registry_value(key: &str, value: &str) -> Result<Option<String>, String> {
    let output = command_output("reg.exe", &["query", key, "/v", value])?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.lines().find_map(|line| {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let name = parts.next()?;
        let kind = parts.next()?;
        if name == value && kind.starts_with("REG_") {
            Some(parts.collect::<Vec<_>>().join(" "))
        } else {
            None
        }
    }))
}

#[cfg(windows)]
fn set_registry_value(key: &str, value: &str, data: Option<&str>) -> Result<(), String> {
    let output = match data {
        Some(data) => command_output(
            "reg.exe",
            &["add", key, "/v", value, "/t", "REG_SZ", "/d", data, "/f"],
        )?,
        None => command_output("reg.exe", &["delete", key, "/v", value, "/f"])?,
    };
    if output.status.success() {
        return Ok(());
    }
    if data.is_none() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr.contains("unable to find")
            || stderr.contains("cannot find")
            || stderr.contains("specified value does not exist")
        {
            return Ok(());
        }
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

#[cfg(windows)]
fn user_path() -> Result<String, String> {
    Ok(registry_value(r"HKCU\Environment", "Path")?.unwrap_or_default())
}

#[cfg(windows)]
fn set_user_path(value: &str) -> Result<(), String> {
    let output = command_output(
        "reg.exe",
        &[
            "add",
            r"HKCU\Environment",
            "/v",
            "Path",
            "/t",
            "REG_EXPAND_SZ",
            "/d",
            value,
            "/f",
        ],
    )?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(windows)]
fn same_path(left: &str, right: &Path) -> bool {
    std::fs::canonicalize(left)
        .ok()
        .zip(std::fs::canonicalize(right).ok())
        .is_some_and(|(left, right)| left == right)
        || left
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(windows)]
fn status() -> Result<SystemIntegrationStatus, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let path_entry = cli_directory()?;
    let startup_enabled = registry_value(STARTUP_KEY, STARTUP_VALUE)?.is_some_and(|value| {
        value
            .trim_matches('"')
            .eq_ignore_ascii_case(&executable.to_string_lossy())
    });
    let path_enabled = user_path()?
        .split(';')
        .any(|entry| !entry.trim().is_empty() && same_path(entry.trim(), &path_entry));
    Ok(SystemIntegrationStatus {
        startup_enabled,
        path_enabled,
        path_entry: path_entry.display().to_string(),
        supported: true,
    })
}

#[cfg(not(windows))]
fn status() -> Result<SystemIntegrationStatus, String> {
    Ok(SystemIntegrationStatus {
        startup_enabled: false,
        path_enabled: false,
        path_entry: executable_directory()?.display().to_string(),
        supported: false,
    })
}

#[cfg(windows)]
fn set_startup(enabled: bool) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    set_registry_value(
        STARTUP_KEY,
        STARTUP_VALUE,
        enabled.then(|| executable.to_string_lossy()).as_deref(),
    )
}

#[cfg(not(windows))]
fn set_startup(_enabled: bool) -> Result<(), String> {
    Err("system startup integration is currently supported on Windows only".into())
}

#[cfg(windows)]
fn set_path(enabled: bool) -> Result<(), String> {
    let entry = cli_directory()?.to_string_lossy().to_string();
    let current = user_path()?;
    let mut values: Vec<String> = current
        .split(';')
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .collect();
    values.retain(|value| !same_path(value.trim(), Path::new(&entry)));
    if enabled {
        values.push(entry);
    }
    set_user_path(&values.join(";"))
}

#[cfg(not(windows))]
fn set_path(_enabled: bool) -> Result<(), String> {
    Err("user PATH integration is currently supported on Windows only".into())
}

fn trace(state: &AppState, operation: &'static str, status: &'static str) {
    let _ = state.runtime_logs.append(
        deepagent_app_core::NewRuntimeLogEntry::info("system_integration", operation)
            .with_data(serde_json::json!({ "status": status })),
    );
}

#[tauri::command]
pub async fn system_integration_status(
    state: State<'_, AppState>,
) -> Result<SystemIntegrationStatus, String> {
    let result = run_blocking(status).await;
    trace(
        &state,
        "status",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[tauri::command]
pub async fn system_integration_set_startup(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SystemIntegrationStatus, String> {
    let result = run_blocking(move || {
        set_startup(enabled)?;
        status()
    })
    .await;
    trace(
        &state,
        "set_startup",
        if result.is_ok() {
            "completed"
        } else {
            "failed"
        },
    );
    result
}

#[tauri::command]
pub async fn system_integration_set_path(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SystemIntegrationStatus, String> {
    let result = run_blocking(move || {
        set_path(enabled)?;
        status()
    })
    .await;
    trace(
        &state,
        "set_path",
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
    #[test]
    fn startup_value_name_is_stable() {
        assert_eq!(super::STARTUP_VALUE, "DeepAgentStudio");
    }
}
