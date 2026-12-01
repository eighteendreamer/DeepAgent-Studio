//! Fixed reviewed DeepAgent build; no PATH fallback or first-use trust for executable code.
use super::*;
use crate::runtime_service::{ArchiveKind, Platform, RuntimeArtifact, RuntimeEntry};
// Published archive was re-downloaded and matched the reviewed release hash.
pub const ID: &str = "cua-driver-0.69.0";
pub const VERSION: &str = "0.69.0+deepagent.p2.1";
pub const ARCHIVE_SHA256: &str = "59b2f7c6014788815d5b0a47365461ddd2e822992a06d62337c4112768ad7b98";
const FILES: &[(&str, &str)] = &[
    (
        "cua-driver.exe",
        "8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896",
    ),
    (
        "cua-cursor-theme.exe",
        "a049150f51ee1a16143e45e199534e59bb5b21df6fdb646612850f43193351a9",
    ),
    (
        "cua-driver-uia.exe",
        "f47d055f46eddc0356e6e0a53a3ec96bab9a1b002bcd57e302b04bafbfec7e40",
    ),
];

pub fn entry() -> RuntimeEntry {
    RuntimeEntry {
        id: ID.into(), name: "Cua Driver (DeepAgent)".into(), version: VERSION.into(),
        capability: "computer-control".into(), size_bytes: 25897656,
        probe: "cua-driver.exe".into(), system_probe_paths: Vec::new(),
        artifacts: [(Platform::WindowsX64, RuntimeArtifact {
            url: "https://github.com/eighteendreamer/DeepAgent-Studio/releases/download/cua-driver-deepagent-v0.69.0-p2.1/deepagent-cua-driver-0.69.0-p2.1-windows-x64.zip".into(),
            mirror_urls: Vec::new(), sha256: Some(ARCHIVE_SHA256.into()),
            dest_subdir: "computer-control/cua-0.69.0-deepagent-p2.1".into(),
            file_name: "cua-driver.zip".into(), archive: ArchiveKind::Zip,
            probe: Some("runtime/cua-driver.exe".into()), files: Vec::new(),
            allow_unpinned_files: false,
        })].into_iter().collect(),
    }
}

pub fn verify(binary: &Path) -> Result<()> {
    if binary
        .file_name()
        .is_none_or(|name| name != "cua-driver.exe")
    {
        return Err(CoreError::invalid("invalid managed Driver executable"));
    }
    let root = binary
        .parent()
        .ok_or_else(|| CoreError::invalid("missing Driver root"))?;
    for entry in std::fs::read_dir(root)
        .map_err(|e| CoreError::other(format!("Driver directory inspection: {e}")))?
    {
        let entry =
            entry.map_err(|e| CoreError::other(format!("Driver directory inspection: {e}")))?;
        if !FILES.iter().any(|(name, _)| entry.file_name() == *name) {
            return Err(CoreError::invalid(
                "unexpected file in the managed Driver directory; repair the resource",
            ));
        }
    }
    for (name, expected) in FILES {
        let path = root.join(name);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|e| CoreError::invalid(format!("Driver resource incomplete ({name}): {e}")))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || file_hash(&path)? != *expected
        {
            return Err(CoreError::invalid(format!(
                "Driver integrity mismatch: {name}; repair the resource"
            )));
        }
    }
    Ok(())
}
