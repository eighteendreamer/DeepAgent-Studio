//! One thread-bound hotkey shared by live foreground leases. Failure to arm
//! blocks foreground delivery. The thread never reads ordinary keystrokes.
use super::*;

pub(in crate::computer_control) struct EmergencyStop {
    shutdown: std::sync::mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for EmergencyStop {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl EmergencyStop {
    #[cfg(all(test, windows))]
    pub(in crate::computer_control) fn simulate_hotkey(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            System::Threading::GetThreadId,
            UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY},
        };
        let handle = self.thread.as_ref().unwrap().as_raw_handle();
        let id = unsafe { GetThreadId(handle.cast()) };
        assert_ne!(id, 0);
        assert_ne!(unsafe { PostThreadMessageW(id, WM_HOTKEY, 1, 0) }, 0);
    }

    #[cfg(not(windows))]
    pub(in crate::computer_control) fn arm(_: &Arc<ComputerControlService>) -> Result<Arc<Self>> {
        Err(CoreError::invalid("foreground input unavailable"))
    }

    #[cfg(windows)]
    pub(in crate::computer_control) fn arm(
        host: &Arc<ComputerControlService>,
    ) -> Result<Arc<Self>> {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
                VK_F10,
            },
            WindowsAndMessaging::{PeekMessageW, PM_REMOVE, WM_HOTKEY},
        };
        let mut slot = host.emergency.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(active) = slot.upgrade() {
            return Ok(active);
        }
        let weak = Arc::downgrade(host);
        let runtime = tokio::runtime::Handle::current();
        let (shutdown, stop) = std::sync::mpsc::channel();
        let (ready, result) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("computer-stop".into())
            .spawn(move || {
                let hwnd = std::ptr::null_mut();
                let modifiers = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
                // The registration and the message queue belong to this thread.
                if unsafe { RegisterHotKey(hwnd, 1, modifiers, VK_F10.into()) } == 0 {
                    let _ = ready.send(Err(std::io::Error::last_os_error()));
                    return;
                }
                let _ = ready.send(Ok(()));
                while matches!(
                    stop.recv_timeout(Duration::from_millis(15)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    let mut msg = unsafe { std::mem::zeroed() };
                    if unsafe { PeekMessageW(&mut msg, hwnd, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) } != 0
                    {
                        if let Some(host) = weak.upgrade() {
                            runtime.spawn(async move {
                                if let Err(error) = host.revoke().await {
                                    tracing::error!(%error, "computer emergency stop cleanup failed");
                                }
                            });
                        }
                        break;
                    }
                }
                unsafe { UnregisterHotKey(hwnd, 1) };
            })
            .map_err(|e| CoreError::other(format!("computer stop thread: {e}")))?;
        let guard = Arc::new(Self {
            shutdown,
            thread: Some(thread),
        });
        result
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| CoreError::invalid("computer emergency stop unavailable"))?
            .map_err(|e| CoreError::invalid(format!("Ctrl+Alt+Shift+F10 unavailable: {e}")))?;
        *slot = Arc::downgrade(&guard);
        Ok(guard)
    }
}
