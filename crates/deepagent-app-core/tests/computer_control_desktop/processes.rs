//! Native process witnesses, selected only by this fixture's private executable root.
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        },
    },
};

pub(super) struct Process {
    pub name: String,
    pub pid: u32,
    handle: OwnedHandle,
}

impl Process {
    pub fn running(&self) -> bool {
        let state = unsafe { WaitForSingleObject(self.handle.as_raw_handle().cast(), 0) };
        assert!(
            matches!(state, WAIT_OBJECT_0 | WAIT_TIMEOUT),
            "native process witness must be valid"
        );
        state == WAIT_TIMEOUT
    }
    pub fn crash(&self) {
        assert_ne!(
            unsafe { TerminateProcess(self.handle.as_raw_handle().cast(), 123) },
            0
        );
    }
}

pub(super) fn owned(root: &Path) -> Vec<Process> {
    let root = root.canonicalize().unwrap();
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    assert_ne!(snapshot, INVALID_HANDLE_VALUE);
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.cast()) };
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of_val(&entry) as u32;
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle().cast(), &mut entry) };
    while more != 0 {
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                0,
                entry.th32ProcessID,
            )
        };
        if !handle.is_null() {
            let handle = unsafe { OwnedHandle::from_raw_handle(handle.cast()) };
            let mut buffer = vec![0u16; 32768];
            let mut length = buffer.len() as u32;
            if unsafe {
                QueryFullProcessImageNameW(
                    handle.as_raw_handle().cast(),
                    0,
                    buffer.as_mut_ptr(),
                    &mut length,
                )
            } != 0
            {
                let path = PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize]));
                if path
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&root))
                {
                    found.push(Process {
                        pid: entry.th32ProcessID,
                        name: path.file_name().unwrap().to_string_lossy().into_owned(),
                        handle,
                    });
                }
            }
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle().cast(), &mut entry) };
    }
    found
}
