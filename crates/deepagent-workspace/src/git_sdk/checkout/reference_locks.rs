//! Record native reference-lock identities before checkout. On Windows, recovery
//! retires those exact file objects by handle, never a path that could be replaced.
use super::*;
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct OwnedLock {
    name: String,
    identity: Vec<u64>,
}

fn path(repo: &Repository, name: &str) -> Result<PathBuf, Error> {
    if name == "HEAD" {
        return Ok(repo.path().join("HEAD.lock"));
    }
    if !git2::Reference::is_valid_name(name)
        || !["refs/heads/", "refs/remotes/"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return Err(Error::from_str("invalid checkout reference lock"));
    }
    Ok(repo.commondir().join(format!("{name}.lock")))
}
pub(super) fn capture(
    repo: &Repository,
    branch: &str,
    additional: &[&str],
) -> Result<Vec<OwnedLock>, Error> {
    ["HEAD", branch]
        .into_iter()
        .chain(additional.iter().copied())
        .map(|name| {
            let file = fs::File::open(path(repo, name)?).map_err(io)?;
            Ok(OwnedLock {
                name: name.into(),
                identity: identity(&file)?,
            })
        })
        .collect()
}

#[cfg(windows)]
fn identity(file: &fs::File) -> Result<Vec<u64>, Error> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: owned live file handle and writable, correctly sized API structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io(std::io::Error::last_os_error()));
    }
    if info.dwFileAttributes & 0x400 != 0 {
        return Err(Error::from_str("reference lock crosses a reparse point"));
    }
    Ok(vec![
        info.dwVolumeSerialNumber as u64,
        (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
        (info.ftCreationTime.dwHighDateTime as u64) << 32
            | info.ftCreationTime.dwLowDateTime as u64,
    ])
}
#[cfg(not(windows))]
fn identity(_file: &fs::File) -> Result<Vec<u64>, Error> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub(super) fn retire(repo: &Repository, locks: &[OwnedLock], target: Oid) -> Result<(), Error> {
    use std::{
        io::Read,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
    };
    if locks.len() > 16 {
        return Err(Error::from_str("invalid checkout lock journal"));
    }
    let mut verified = Vec::new();
    for lock in locks {
        // Deny simultaneous writers/deleters, including live external Git. The
        // DELETE right lets us retire the exact object rather than unlink by path.
        let mut options = fs::OpenOptions::new();
        options
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = match options.open(path(repo, &lock.name)?) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(io(e)),
        };
        if identity(&file)? != lock.identity {
            return Err(Error::from_str(
                "reference lock identity changed; foreign lock retained",
            ));
        }
        let mut content = Vec::new();
        (&file).take(128).read_to_end(&mut content).map_err(io)?;
        if !content.is_empty() && content != format!("{target}\n").as_bytes() {
            return Err(Error::from_str(
                "reference lock content changed; retained for manual inspection",
            ));
        }
        verified.push(file);
    }
    for file in verified {
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the validated file handle remains owned and disallows replacing
        // its path. The pointer and size correspond to FILE_DISPOSITION_INFO.
        if unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        } == 0
        {
            return Err(io(std::io::Error::last_os_error()));
        }
    }
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn retire(repo: &Repository, locks: &[OwnedLock], _target: Oid) -> Result<(), Error> {
    for lock in locks {
        if path(repo, &lock.name)?.exists() {
            return Err(Error::from_str(
                "reference lock retained; inspect the stopped Git process before removing it",
            ));
        }
    }
    Ok(())
}
