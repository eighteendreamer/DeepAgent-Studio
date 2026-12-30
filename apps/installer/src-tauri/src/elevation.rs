//! The WebView always runs as the interactive desktop user. Only a copy of
//! this executable with the fixed machine-install entry point requests UAC.
use crate::{platform::wide, InstallOptions};
use std::{
    env,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
};
use windows::{
    core::{w, Owned, PCWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0},
        Security::{
            GetTokenInformation, TokenElevation, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
            TOKEN_ELEVATION, TOKEN_QUERY,
        },
        System::Threading::{
            CreateProcessWithTokenW, GetExitCodeProcess, OpenProcess, OpenProcessToken,
            WaitForSingleObject, INFINITE, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
            STARTUPINFOW,
        },
        UI::{
            Shell::{
                ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            },
            WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL},
        },
    },
};

pub const WORKER: &str = "--install-machine";

// Use the desktop's token even when the person who approved UAC is a
// different account. No inherited caller arguments or elevated environment.
pub fn relaunch_as_user() -> windows::core::Result<()> {
    let exe = wide(env::current_exe().map_err(|_| windows::core::Error::from_win32())?);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let shell = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
        let mut token = HANDLE::default();
        OpenProcessToken(
            *shell,
            TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY,
            &mut token,
        )?;
        let token = Owned::new(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0;
        GetTokenInformation(
            *token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )?;
        if elevation.TokenIsElevated != 0 {
            return Err(windows::core::Error::new(
                windows::Win32::Foundation::E_ACCESSDENIED,
                "桌面会话也在以管理员身份运行",
            ));
        }
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut child = PROCESS_INFORMATION::default();
        CreateProcessWithTokenW(
            *token,
            Default::default(),
            PCWSTR(exe.as_ptr()),
            None,
            Default::default(),
            None,
            PCWSTR::null(),
            &startup,
            &mut child,
        )?;
        drop(Owned::new(child.hThread));
        drop(Owned::new(child.hProcess));
        Ok(())
    }
}

pub fn run_machine(options: &InstallOptions, started: impl FnOnce()) -> Result<(), String> {
    let exe: PathBuf = env::current_exe().map_err(|e| e.to_string())?;
    let file = wide(&exe);
    // The caller has validated the absolute path and rejected quotes, NULs
    // and non-product directory names. The worker validates it independently.
    let args = wide(format!(
        "{WORKER} {} {} \"{}\"",
        options.desktop_shortcut, options.start_menu_shortcut, options.directory
    ));
    let process = std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let result = ShellExecuteExW(&mut info);
        CoUninitialize();
        result.map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                "UAC_CANCELLED".into()
            } else {
                format!("无法请求管理员权限：{e}")
            }
        })?;
        if info.hProcess.is_invalid() {
            return Err("无法获取全用户安装进程".to_string());
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess.0))
    })
    .join()
    .map_err(|_| "管理员授权线程意外退出".to_string())??;
    started();
    unsafe {
        if WaitForSingleObject(HANDLE(process.as_raw_handle()), INFINITE) != WAIT_OBJECT_0 {
            return Err("无法等待全用户安装进程".into());
        }
        let mut status = 0;
        GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut status)
            .map_err(|e| e.to_string())?;
        if status != 0 {
            return Err(format!("全用户安装未成功（退出码 {status}）"));
        }
    }
    Ok(())
}
