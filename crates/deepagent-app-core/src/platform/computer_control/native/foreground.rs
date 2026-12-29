//! One explicit collaboration interval. Driver owns activation and all input.
//! Only remember the previous window locally, never forward its identity to the model.
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Window {
    pid: u32,
    thread: u32,
    id: u64,
}

impl Window {
    fn lookup(id: u64) -> Option<Self> {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(id as _, &mut pid) };
        (thread != 0 && pid != 0).then_some(Self { pid, thread, id })
    }

    fn current() -> Option<Self> {
        Self::lookup(unsafe { GetForegroundWindow() } as u64)
    }
}

pub(in crate::computer_control) struct ForegroundSession {
    target: Window,
    previous: Option<Window>,
    _owner: tokio::sync::OwnedMutexGuard<()>,
}

impl ForegroundSession {
    pub(in crate::computer_control) fn begin(
        host: &ComputerControlService,
        pid: u32,
        id: u64,
    ) -> Result<Self> {
        let owner = host
            .foreground
            .clone()
            .try_lock_owned()
            .map_err(|_| CoreError::invalid("another run owns foreground collaboration"))?;
        let target = Window::lookup(id)
            .filter(|w| w.pid == pid && w.pid != std::process::id())
            .ok_or_else(|| CoreError::invalid("foreground target identity changed"))?;
        Ok(Self {
            target,
            previous: Window::current().filter(|w| *w != target),
            _owner: owner,
        })
    }

    pub(in crate::computer_control) fn check(&self, pid: u32, id: u64) -> Result<()> {
        if (pid, id) != (self.target.pid, self.target.id) || Window::current() != Some(self.target)
        {
            return Err(CoreError::invalid(
                "foreground collaboration interrupted: target or focus changed, no further input allowed",
            ));
        }
        Ok(())
    }

    pub(in crate::computer_control) fn finish(&mut self) -> &'static str {
        let Some(previous) = self.previous.take() else {
            return "not_needed";
        };
        // A user switch, closed/reused HWND or minimized original wins. Do not
        // force activation or synthesize keyboard input to bypass a refusal.
        if Window::lookup(previous.id) != Some(previous)
            || unsafe { IsWindowVisible(previous.id as _) == 0 || IsIconic(previous.id as _) != 0 }
            || Window::current() != Some(self.target)
        {
            return "skipped";
        }
        if unsafe { SetForegroundWindow(previous.id as _) } == 0 {
            tracing::warn!("Windows declined to restore the previous foreground window");
            return "declined";
        }
        if Window::current() == Some(previous) {
            "restored"
        } else {
            "unconfirmed"
        }
    }
}

impl Drop for ForegroundSession {
    fn drop(&mut self) {
        self.finish();
    }
}
