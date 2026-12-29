//! Host capability snapshot. Actual admission also requires the live MCP schema.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerCapabilities {
    pub platform: String,
    pub supported: bool,
    pub background_input: bool,
    pub foreground_input: bool,
    pub virtual_cursor: bool,
}

pub(super) const SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));

pub(super) fn current(verified: bool) -> ComputerCapabilities {
    let available = SUPPORTED && verified;
    ComputerCapabilities {
        platform: if SUPPORTED {
            "windows-x64".into()
        } else {
            format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
        },
        supported: SUPPORTED,
        background_input: available,
        foreground_input: available,
        virtual_cursor: available,
    }
}
