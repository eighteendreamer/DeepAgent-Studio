//! Shared native resource archive extraction; Tauri's limits and path checks.
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
pub fn extract(source: &Path, dest: &Path) -> io::Result<PathBuf> {
    let mut archive = zip::ZipArchive::new(fs::File::open(source)?)?;
    if archive.len() > 10_000 {
        return Err(io::Error::other("ZIP 包超过 10000 个文件"));
    }
    let mut remaining = 512 * 1024 * 1024u64;
    let mut roots = BTreeSet::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let path = entry
            .enclosed_name()
            .ok_or_else(|| io::Error::other("ZIP 包包含越界路径"))?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(io::Error::other("ZIP 包不支持符号链接"));
        }
        if let Some(root) = path.components().next() {
            roots.insert(root.as_os_str().to_owned());
        }
        let target = dest.join(&path);
        if entry.is_dir() {
            fs::create_dir_all(target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = fs::File::create(target)?;
            let written = io::copy(&mut entry.by_ref().take(remaining + 1), &mut file)?;
            if written > remaining {
                return Err(io::Error::other("ZIP 包解压后超过 512 MB"));
            }
            remaining -= written;
        }
    }
    if roots.len() == 1 {
        let candidate = dest.join(roots.into_iter().next().unwrap());
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Ok(dest.to_owned())
}
