//! Canonical host target information shared by settings, runtimes and UI DTOs.
//!
//! A desktop build has one compile-time target. Platform-specific features are
//! selected from this value instead of being inferred independently by each
//! consumer. Runtime availability still depends on the resource registry and
//! live probes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HostPlatform {
    WindowsX64,
    WindowsArm64,
    MacOsX64,
    MacOsArm64,
    LinuxX64,
    LinuxArm64,
    Unsupported,
}

impl HostPlatform {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    pub const fn current() -> Self {
        Self::WindowsX64
    }

    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    pub const fn current() -> Self {
        Self::WindowsArm64
    }

    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    pub const fn current() -> Self {
        Self::MacOsX64
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    pub const fn current() -> Self {
        Self::MacOsArm64
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub const fn current() -> Self {
        Self::LinuxX64
    }

    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    pub const fn current() -> Self {
        Self::LinuxArm64
    }

    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    pub const fn current() -> Self {
        Self::Unsupported
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::WindowsX64 => "windows-x64",
            Self::WindowsArm64 => "windows-arm64",
            Self::MacOsX64 => "macos-x64",
            Self::MacOsArm64 => "macos-arm64",
            Self::LinuxX64 => "linux-x64",
            Self::LinuxArm64 => "linux-arm64",
            Self::Unsupported => "unsupported",
        }
    }

    pub const fn is_windows(self) -> bool {
        matches!(self, Self::WindowsX64 | Self::WindowsArm64)
    }

    pub const fn is_unix(self) -> bool {
        matches!(
            self,
            Self::MacOsX64 | Self::MacOsArm64 | Self::LinuxX64 | Self::LinuxArm64
        )
    }
}

#[cfg(test)]
mod tests {
    use super::HostPlatform;

    #[test]
    fn current_platform_has_stable_id() {
        assert!(!HostPlatform::current().id().is_empty());
    }

    #[test]
    fn platform_families_are_explicit() {
        assert!(HostPlatform::WindowsX64.is_windows());
        assert!(HostPlatform::MacOsArm64.is_unix());
        assert!(HostPlatform::LinuxX64.is_unix());
        assert!(!HostPlatform::Unsupported.is_windows());
    }
}
