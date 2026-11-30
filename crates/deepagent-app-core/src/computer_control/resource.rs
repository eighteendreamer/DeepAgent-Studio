//! Fixed official artifact; no PATH fallback or first-use trust for executable code.
use super::*;
use crate::runtime_service::{ArchiveKind, Platform, RuntimeArtifact, RuntimeEntry};
pub const ID: &str = "cua-driver-0.69.0";
pub const VERSION: &str = "0.69.0";
pub const ARCHIVE_SHA256: &str = "5c15c75b7c9e3d675dd68a4bb3b619ce4c64afee55cfd1d4c537b9dce9299088";
const FILES: &[(&str, &str)] = &[
    (
        "cua-driver.exe",
        "71c6a8f85f42b5c46c657e2eb277516d44e540b0eeddf197ac4ed6a60dc9b70f",
    ),
    (
        "cua-driver-uia.exe",
        "ef011755a930af02eb422b211a60aef814e11bc6e0b4bd34e9fcf6aa083fcdee",
    ),
    (
        "cua-cursor-theme.exe",
        "73617be02fbf147089c128f78d13b2c3d3b09d36b3da3c58e513f3044c42e23f",
    ),
    (
        "cua_driver_sdk.dll",
        "9dfdb996824b2b4c0e44531effc48fc97ce13c4515a3726e17abf87d8b1ca55a",
    ),
    (
        "cua_driver_node_runtime.node",
        "ba35da058f04629e7d14e2c7b398bd524bedbbe9564b59beb6bd122fc9630d16",
    ),
    (
        "cua_driver_abi.h",
        "c17169f41da321baa5e7e953323c3ad660b00790176ba381e93189fba3506587",
    ),
];

pub fn entry() -> RuntimeEntry {
    RuntimeEntry { id: ID.into(), name: "Cua Driver".into(), version: VERSION.into(), capability: "computer-control".into(), size_bytes: 32782123,
        probe: "cua-driver.exe".into(), system_probe_paths: Vec::new(), artifacts: [(Platform::WindowsX64, RuntimeArtifact {
            url: "https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.69.0/cua-driver-rs-0.69.0-windows-x86_64-binary.zip".into(),
            mirror_urls: Vec::new(), sha256: Some(ARCHIVE_SHA256.into()), dest_subdir: "computer-control/cua-0.69.0".into(),
            file_name: "cua-driver.zip".into(), archive: ArchiveKind::Zip, probe: None, files: Vec::new(), allow_unpinned_files: false,
        })].into_iter().collect() }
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
