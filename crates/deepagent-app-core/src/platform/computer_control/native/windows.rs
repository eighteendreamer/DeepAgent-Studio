//! Project OS window ownership onto already-qualified application PIDs.
//! UWP frames are accepted only from the actual system ApplicationFrameHost;
//! returned targets are the app-owned CoreWindow, preserving exact PID/HWND checks.
use super::{process_image_path, process_path, CoreError, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, RECT},
    System::SystemInformation::GetSystemDirectoryW,
    UI::{
        HiDpi::{
            SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        },
        WindowsAndMessaging::{
            EnumChildWindows, EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, ShowWindow, SW_RESTORE,
        },
    },
};

fn class_is(window: HWND, expected: &str) -> bool {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    length > 0 && String::from_utf16_lossy(&buffer[..length as usize]) == expected
}

pub(in crate::computer_control) fn restore_window(pid: u32, window_id: u64) -> Result<Value> {
    let window = window_id as usize as HWND;
    let mut owner = 0;
    if unsafe { GetWindowThreadProcessId(window, &mut owner) } == 0 || owner != pid {
        return Err(CoreError::invalid(
            "computer target window is unavailable or belongs to another process",
        ));
    }
    if unsafe { IsIconic(window) } != 0 {
        unsafe { ShowWindow(window, SW_RESTORE) };
    }
    Ok(json!({"effect":"restored", "pid":pid, "window_id":window_id, "minimized":false}))
}

fn authorized_window(owner: u32, window_id: u64, allowed: Option<&[u32]>) -> Option<(u32, HWND)> {
    let window = window_id as usize as HWND;
    let mut current_owner = 0;
    if unsafe { GetWindowThreadProcessId(window, &mut current_owner) } == 0
        || current_owner != owner
    {
        return None;
    }
    if allowed.is_some_and(|pids| pids.contains(&owner))
        || (allowed.is_none() && !class_is(window, "ApplicationFrameWindow"))
    {
        return Some((owner, window));
    }
    if !class_is(window, "ApplicationFrameWindow") {
        return None;
    }
    let mut directory = [0u16; 32768];
    let length = unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), directory.len() as u32) };
    if length == 0 || length as usize >= directory.len() {
        return None;
    }
    let trusted = PathBuf::from(String::from_utf16_lossy(&directory[..length as usize]))
        .join("ApplicationFrameHost.exe")
        .canonicalize()
        .ok()?;
    if process_path(owner).ok()? != trusted {
        return None;
    }
    struct Scan {
        app: Option<(u32, HWND)>,
        ambiguous: bool,
    }
    unsafe extern "system" fn child(window: HWND, context: LPARAM) -> BOOL {
        let scan = &mut *(context as *mut Scan);
        if class_is(window, "Windows.UI.Core.CoreWindow") {
            let mut pid = 0;
            if GetWindowThreadProcessId(window, &mut pid) == 0
                || pid == 0
                || scan
                    .app
                    .is_some_and(|previous| previous.0 != pid || previous.1 != window)
            {
                scan.ambiguous = true;
            } else {
                scan.app = Some((pid, window));
            }
        }
        1
    }
    let mut scan = Scan {
        app: None,
        ambiguous: false,
    };
    unsafe { EnumChildWindows(window, Some(child), &mut scan as *mut Scan as LPARAM) };
    scan.app
        .filter(|(pid, _)| !scan.ambiguous && allowed.is_none_or(|pids| pids.contains(pid)))
}

/// Discovery belongs to the host application-identity boundary: no UIA tree,
/// pixels or input are read here. Metadata is read only after qualification.
pub(in crate::computer_control) fn authorized_windows(
    allowed: &[u32],
    executable: Option<&Path>,
) -> Result<Vec<Value>> {
    struct DpiContext(DPI_AWARENESS_CONTEXT);
    impl Drop for DpiContext {
        fn drop(&mut self) {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if previous.is_null() {
        return Err(CoreError::other(
            "computer window geometry context unavailable",
        ));
    }
    let _context = DpiContext(previous);
    struct Scan<'a> {
        allowed: &'a [u32],
        executable: Option<&'a Path>,
        windows: Vec<Value>,
    }
    unsafe extern "system" fn window(hwnd: HWND, context: LPARAM) -> BOOL {
        let scan = &mut *(context as *mut Scan<'_>);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut owner = 0;
        if GetWindowThreadProcessId(hwnd, &mut owner) == 0 {
            return 1;
        }
        let selection = authorized_window(
            owner,
            hwnd as usize as u64,
            scan.executable.map(|_| scan.allowed),
        );
        let Some((pid, target)) = selection else {
            return 1;
        };
        let identity = if scan.executable.is_some() {
            process_path(pid)
        } else {
            process_image_path(pid)
        };
        let Ok(path) = identity else {
            return 1;
        };
        if scan.executable.is_some_and(|executable| path != executable) {
            return 1;
        }
        if scan
            .windows
            .iter()
            .any(|row| row["window_id"] == target as usize as u64)
        {
            return 1;
        }
        let mut title = [0u16; 4096];
        let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let mut bounds: RECT = std::mem::zeroed();
        if length <= 0 || GetWindowRect(target, &mut bounds) == 0 {
            return 1;
        }
        scan.windows.push(json!({
            "window_id": target as usize as u64, "pid": pid,
            "app_name": path.file_stem().unwrap_or_default().to_string_lossy(),
            "title": String::from_utf16_lossy(&title[..length as usize]),
            "bounds": {"x": bounds.left, "y": bounds.top,
                "width": bounds.right - bounds.left, "height": bounds.bottom - bounds.top},
            "layer": 0, "minimized": IsIconic(hwnd) != 0,
            "is_on_screen": IsIconic(hwnd) == 0, "z_index": null
        }));
        1
    }
    let mut scan = Scan {
        allowed,
        executable,
        windows: Vec::new(),
    };
    if unsafe { EnumWindows(Some(window), &mut scan as *mut Scan<'_> as LPARAM) } == 0 {
        return Err(CoreError::other(format!(
            "computer window discovery: {}",
            std::io::Error::last_os_error()
        )));
    }
    let count = scan.windows.len();
    for (index, row) in scan.windows.iter_mut().enumerate() {
        row["z_index"] = (count - index).into();
    }
    Ok(scan.windows)
}
