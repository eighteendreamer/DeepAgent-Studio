//! Windows cursor injection. Never changes focus or clipboard; refuses a changed target.
#[cfg(windows)]
pub fn target() -> usize {
    // SAFETY: querying the foreground window has no pointer preconditions.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as usize }
}

#[cfg(not(windows))]
pub fn target() -> usize {
    0
}

#[cfg(windows)]
pub fn insert(expected: usize, text: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    // Do not inject while the shortcut modifiers are still held.
    for _ in 0..100 {
        if expected == 0 || target() != expected {
            return Err("输入窗口已改变，文本已保留在最近听写记录。".into());
        }
        let held = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .into_iter()
            .any(|key| unsafe { GetAsyncKeyState(key as i32) } < 0);
        if !held {
            let inputs = unicode_inputs(text);
            if inputs.is_empty() {
                return Ok(());
            }
            // SAFETY: the contiguous INPUT array remains valid for this synchronous call.
            let sent = unsafe {
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            return if sent as usize == inputs.len() {
                Ok(())
            } else {
                Err("系统未完整接受听写输入（目标可能以管理员权限运行），请从记录复制文本。".into())
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err("快捷键修饰键尚未松开，文本已保留在最近听写记录。".into())
}

#[cfg(windows)]
fn unicode_inputs(text: &str) -> Vec<windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    text.encode_utf16()
        .flat_map(|unit| {
            [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            })
        })
        .collect()
}

#[cfg(not(windows))]
pub fn insert(_: usize, _: &str) -> Result<(), String> {
    Err("全局听写暂仅支持 Windows。".into())
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn unicode_input_pairs_include_surrogate_pairs_without_keyboard_shortcuts() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let inputs = super::unicode_inputs("中😀");
        assert_eq!(inputs.len(), 6);
        for pair in inputs.chunks_exact(2) {
            unsafe {
                assert_eq!(pair[0].Anonymous.ki.wVk, 0);
                assert_eq!(pair[0].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
                assert_eq!(
                    pair[1].Anonymous.ki.dwFlags,
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                );
                assert_eq!(pair[0].Anonymous.ki.wScan, pair[1].Anonymous.ki.wScan);
            }
        }
    }
}
