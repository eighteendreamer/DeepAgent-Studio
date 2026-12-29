//! Scoped OS identities and window metadata. Cua owns UIA, capture and input.
use super::*;
mod browser;
mod emergency;
pub(super) mod system;
pub(super) use browser::{validate_browser_application, BrowserProcess};
pub(super) use emergency::EmergencyStop;

/// Start one local application without invoking a shell. The caller still
/// performs the run authorization check before reaching this function.
pub(super) fn launch_application(
    executable: &str,
    allowed_executable: Option<&Path>,
) -> Result<serde_json::Value> {
    let executable = executable.trim();
    if executable.is_empty() || executable.contains('\0') {
        return Err(CoreError::invalid(
            "launch requires an executable path or application name",
        ));
    }
    #[cfg(windows)]
    let program = resolve_windows_executable(executable)?;
    #[cfg(not(windows))]
    let program = PathBuf::from(executable);
    #[cfg(not(windows))]
    let display_program = {
        #[cfg(target_os = "macos")]
        if program
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            || !program.is_file()
        {
            PathBuf::from(executable)
        } else {
            program.clone()
        }
        #[cfg(not(target_os = "macos"))]
        {
            if program.components().count() > 1 && !program.is_file() {
                return Err(CoreError::invalid("application executable was not found"));
            }
            program.clone()
        }
    };
    #[cfg(windows)]
    let display_program = program.clone();
    if let Some(allowed) = allowed_executable {
        let requested = if display_program.exists() {
            display_program
                .canonicalize()
                .map_err(|e| CoreError::invalid(format!("application executable: {e}")))?
        } else {
            display_program.clone()
        };
        let allowed = allowed
            .canonicalize()
            .map_err(|e| CoreError::invalid(format!("authorized application: {e}")))?;
        if requested != allowed {
            return Err(CoreError::invalid(
                "application is outside the authorized computer-control scope",
            ));
        }
    }
    #[cfg(target_os = "macos")]
    let child = if program
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        || !program.is_file()
    {
        std::process::Command::new("/usr/bin/open")
            .args(["-a", executable])
            .spawn()
    } else {
        std::process::Command::new(&program).spawn()
    };
    #[cfg(not(target_os = "macos"))]
    let child = std::process::Command::new(&program).spawn();
    let child =
        child.map_err(|e| CoreError::invalid(format!("unable to launch application: {e}")))?;
    Ok(serde_json::json!({
        "effect": "launched",
        "executable": display_program.to_string_lossy(),
        "pid": child.id(),
        "next": "call windows, then observe the returned pid and window_id"
    }))
}

#[cfg(windows)]
fn resolve_windows_executable(executable: &str) -> Result<PathBuf> {
    let candidate = PathBuf::from(executable);
    let path = if candidate.components().count() > 1 || candidate.is_absolute() {
        candidate
    } else {
        let mut found = None;
        let directories = std::env::var_os("PATH")
            .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
            .unwrap_or_default();
        for directory in directories {
            let path = directory.join(executable);
            if path.is_file() {
                found = Some(path);
                break;
            }
            if path.extension().is_none() {
                let path = path.with_extension("exe");
                if path.is_file() {
                    found = Some(path);
                    break;
                }
            }
        }
        found.ok_or_else(|| CoreError::invalid("application executable was not found"))?
    };
    let path = path
        .canonicalize()
        .map_err(|e| CoreError::invalid(format!("application executable: {e}")))?;
    validate_application(&path)?;
    Ok(path)
}

#[cfg(windows)]
pub(super) fn restore_window(pid: u32, window_id: u64) -> Result<serde_json::Value> {
    windows::restore_window(pid, window_id)
}

#[cfg(not(windows))]
pub(super) fn restore_window(_: u32, _: u64) -> Result<serde_json::Value> {
    Err(CoreError::invalid(
        "restoring minimized windows is unavailable on this accessibility session",
    ))
}

#[cfg(windows)]
mod security;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
mod foreground;
#[cfg(windows)]
pub(super) use foreground::ForegroundSession;

#[cfg(windows)]
pub(super) use windows::authorized_windows;

#[cfg(not(windows))]
pub(super) fn authorized_windows(_: &[u32], _: Option<&Path>) -> Result<Vec<serde_json::Value>> {
    Err(CoreError::invalid(
        "native computer control requires Windows",
    ))
}

/// The pinned WGC release is qualified across legacy and per-monitor targets.
/// Driver owns capture coordinates; the host still requires exact HWND/PID ownership.
#[cfg(windows)]
pub(super) fn validate_visual_window(pid: u32, window_id: u64) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let window = window_id as usize as *mut std::ffi::c_void;
    let mut owner = 0;
    if unsafe { GetWindowThreadProcessId(window, &mut owner) } == 0 || owner != pid {
        return Err(CoreError::invalid(
            "computer target window is unavailable or belongs to another process",
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn validate_visual_window(_: u32, _: u64) -> Result<()> {
    Err(CoreError::invalid("computer visuals require Windows"))
}

pub(super) fn validate_application(path: &Path) -> Result<()> {
    let text = path.to_string_lossy().to_ascii_lowercase();
    if !path.is_file()
        || path
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("exe"))
        || text.starts_with(r"\\?\unc\")
        || std::env::current_exe().ok().as_ref() == Some(&path.to_path_buf())
    {
        return Err(CoreError::invalid("select a local application executable"));
    }
    let identity = format!(
        "{} {}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        version_identity(path)?
    )
    .to_ascii_lowercase();
    if [
        "chrome",
        "chromium",
        "msedge",
        "microsoft edge",
        "firefox",
        "browser",
        "brave",
        "opera.exe",
        "opera browser",
        "vivaldi",
        "iexplore",
        "powershell",
        "pwsh",
        "cmd.exe",
        "windowsterminal",
        "deepagent",
        "cua-driver",
    ]
    .iter()
    .any(|word| identity.contains(word))
    {
        return Err(CoreError::invalid(
            "browsers, terminals and control hosts are outside this desktop profile",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn version_identity(path: &Path) -> Result<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut ignored = 0;
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut ignored) };
    if size == 0 || size > 4 * 1024 * 1024 {
        return Err(CoreError::invalid(
            "application has no readable version identity",
        ));
    }
    let mut bytes = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, bytes.as_mut_ptr().cast()) } == 0 {
        return Err(CoreError::invalid(
            "application version identity unavailable",
        ));
    }
    let query = |key: &str| -> Option<(*const u16, usize)> {
        let key: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
        let mut value = std::ptr::null_mut();
        let mut len = 0;
        (unsafe { VerQueryValueW(bytes.as_ptr().cast(), key.as_ptr(), &mut value, &mut len) } != 0)
            .then_some((value.cast(), len as usize))
    };
    let (translations, length) = query(r"\VarFileInfo\Translation")
        .ok_or_else(|| CoreError::invalid("application translation identity unavailable"))?;
    let translations = unsafe { std::slice::from_raw_parts(translations, length / 2) };
    let mut output = String::new();
    for pair in translations.as_chunks::<2>().0 {
        for field in ["OriginalFilename", "ProductName", "FileDescription"] {
            if let Some((value, len)) = query(&format!(
                r"\StringFileInfo\{:04x}{:04x}\{field}",
                pair[0], pair[1]
            )) {
                output.push_str(&String::from_utf16_lossy(unsafe {
                    std::slice::from_raw_parts(value, len.saturating_sub(1))
                }));
                output.push(' ');
            }
        }
    }
    if output.trim().is_empty() {
        return Err(CoreError::invalid("application identity is empty"));
    }
    Ok(output)
}

#[cfg(not(windows))]
fn version_identity(_: &Path) -> Result<String> {
    Err(CoreError::invalid(
        "native computer control requires Windows",
    ))
}

#[cfg(windows)]
pub(super) fn process_path(pid: u32) -> Result<PathBuf> {
    process_image(pid, true)
}

#[cfg(windows)]
pub(super) fn process_image_path(pid: u32) -> Result<PathBuf> {
    process_image(pid, false)
}

#[cfg(windows)]
fn process_image(pid: u32, standard_only: bool) -> Result<PathBuf> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(CoreError::invalid(format!(
            "computer_target_security_unavailable: target process unavailable: {}",
            std::io::Error::last_os_error()
        )));
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle.cast()) };
    // Discovery and every exact-PID dispatch share this qualification. Keep
    // the process handle through token and image inspection to pin identity.
    if standard_only {
        security::ensure_standard_process(handle.as_raw_handle().cast())?;
    }
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle.as_raw_handle().cast(),
            0,
            buffer.as_mut_ptr(),
            &mut len,
        )
    };
    if ok == 0 {
        return Err(CoreError::invalid("target process identity unavailable"));
    }
    PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]))
        .canonicalize()
        .map_err(|e| CoreError::invalid(format!("target identity: {e}")))
}

#[cfg(not(windows))]
pub(super) fn process_path(_: u32) -> Result<PathBuf> {
    Err(CoreError::invalid(
        "native computer control requires Windows",
    ))
}

#[cfg(not(windows))]
pub(super) fn process_image_path(pid: u32) -> Result<PathBuf> {
    process_path(pid)
}

#[cfg(windows)]
pub(super) fn matching_processes(path: &Path) -> Result<Vec<u32>> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(CoreError::other("process enumeration unavailable"));
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of_val(&entry) as u32;
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) };
    while more != 0 {
        if process_path(entry.th32ProcessID).is_ok_and(|candidate| candidate == path) {
            found.push(entry.th32ProcessID);
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    unsafe {
        CloseHandle(snapshot);
    }
    Ok(found)
}

#[cfg(not(windows))]
pub(super) fn matching_processes(_: &Path) -> Result<Vec<u32>> {
    Ok(Vec::new())
}
