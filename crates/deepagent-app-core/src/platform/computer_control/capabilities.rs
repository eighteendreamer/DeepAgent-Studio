//! Host capability snapshot. Actual admission also requires the live MCP schema.
use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerCapabilities {
    /// Stable OS/CPU target used by resource and packaging decisions.
    pub host_platform: String,
    /// Active computer-control provider, such as Windows CUA or Linux AT-SPI.
    pub platform: String,
    pub system_backend: bool,
    pub observation_only: bool,
    pub supported: bool,
    pub background_input: bool,
    pub foreground_input: bool,
    pub virtual_cursor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Platform {
    Windows,
    Mac,
    X11,
    Wayland,
    Unsupported,
}

impl Platform {
    pub(super) fn linux(session: &str, wayland: bool, display: &str) -> Self {
        if wayland || session.eq_ignore_ascii_case("wayland") {
            Self::Wayland
        } else if display.starts_with(':')
            && (session.is_empty() || session.eq_ignore_ascii_case("x11"))
        {
            Self::X11
        } else {
            Self::Unsupported
        }
    }

    pub(super) fn current() -> Self {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "linux") {
            let env = |key| std::env::var(key).unwrap_or_default();
            Self::linux(
                &env("XDG_SESSION_TYPE"),
                !env("WAYLAND_DISPLAY").is_empty(),
                &env("DISPLAY"),
            )
        } else {
            Self::Unsupported
        }
    }

    pub(super) fn provider(self) -> &'static str {
        match self {
            Self::Windows => "cua-driver",
            Self::Mac => "macos-ax",
            Self::X11 => "linux-x11-atspi",
            Self::Wayland => "linux-wayland-atspi",
            Self::Unsupported => "unsupported",
        }
    }

    pub(super) fn version(self) -> &'static str {
        if self == Self::Windows {
            resource::VERSION
        } else {
            "1"
        }
    }

    pub(super) fn system(self) -> bool {
        self != Self::Windows
    }

    pub(super) fn capabilities(self, state: &State) -> ComputerCapabilities {
        let ready = if self.system() {
            state.system.is_some()
        } else {
            state.driver.is_some()
        };
        let input = ready && !matches!(self, Self::Wayland | Self::Unsupported);
        ComputerCapabilities {
            host_platform: crate::host_platform::HostPlatform::current()
                .id()
                .to_string(),
            platform: if self == Self::Windows {
                crate::host_platform::HostPlatform::current().id()
            } else {
                self.provider()
            }
            .into(),
            supported: self != Self::Unsupported,
            system_backend: self.system(),
            observation_only: self == Self::Wayland,
            background_input: input,
            foreground_input: input && (!self.system() || state.system == Some(true)),
            virtual_cursor: input && self == Self::Windows,
        }
    }
}
