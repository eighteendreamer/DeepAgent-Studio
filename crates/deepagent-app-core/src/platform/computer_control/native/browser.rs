#![allow(dead_code)]
//! Hold the process identity returned by our verified Driver, never discover user profiles.
use super::*;

pub(in crate::computer_control) fn validate_browser_application(path: &Path) -> Result<()> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if !path.is_file()
        || !matches!(name.as_str(), "chrome.exe" | "msedge.exe")
        || path
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(r"\\?\unc\")
    {
        return Err(CoreError::invalid(
            "select a local Chrome or Edge executable",
        ));
    }
    let identity = version_identity(path)?.to_ascii_lowercase();
    if !identity.contains(&name) {
        return Err(CoreError::invalid(
            "browser executable version identity is unavailable",
        ));
    }
    // This path is an identity grant, not a launch command. browser_prepare chooses
    // its platform-attested system installation; a different image fails closed.
    Ok(())
}

#[cfg(windows)]
pub(in crate::computer_control) struct BrowserProcess {
    pid: u32,
    handle: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl BrowserProcess {
    pub fn pin(pid: u32, executable: &Path) -> Result<Self> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if handle.is_null() {
            return Err(CoreError::invalid("owned browser process unavailable"));
        }
        let process = Self {
            pid,
            handle: unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle.cast()) },
        };
        process.validate(executable)?;
        Ok(process)
    }

    pub fn validate(&self, executable: &Path) -> Result<()> {
        if process_path(self.pid)? != executable {
            return Err(CoreError::invalid("owned browser process image changed"));
        }
        self.ensure_alive()
    }

    pub fn ensure_alive(&self) -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject,
        };
        if unsafe { WaitForSingleObject(self.handle.as_raw_handle().cast(), 0) } != WAIT_TIMEOUT {
            return Err(CoreError::invalid(
                "owned browser process identity changed or exited",
            ));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub(in crate::computer_control) struct BrowserProcess;
#[cfg(not(windows))]
impl BrowserProcess {
    pub fn pin(_: u32, _: &Path) -> Result<Self> {
        Err(CoreError::invalid("browser control requires Windows"))
    }
    pub fn ensure_alive(&self) -> Result<()> {
        Err(CoreError::invalid("browser control requires Windows"))
    }
}
