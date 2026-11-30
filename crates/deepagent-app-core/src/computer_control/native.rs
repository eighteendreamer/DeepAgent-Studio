//! OS identity inspection only. Cua retains native observation/input ownership.
use super::*;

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
    for pair in translations.chunks_exact(2) {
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
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(CoreError::invalid("target process unavailable"));
    }
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut len) };
    unsafe {
        CloseHandle(handle);
    }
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
