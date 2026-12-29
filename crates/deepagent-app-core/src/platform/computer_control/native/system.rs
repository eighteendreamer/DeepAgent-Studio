//! System accessibility backends. Only compiled-in code receives the typed request.
//! No user-supplied program name, command, library path or source is evaluated.
use super::*;
use serde_json::Value;

pub(in crate::computer_control) async fn probe() -> Result<bool> {
    let result = request(json!({"action":"probe"}), Default::default()).await?;
    if result["ready"] != true {
        return Err(CoreError::invalid(
            "system accessibility permission unavailable",
        ));
    }
    Ok(result["foreground"] == true)
}

#[cfg(target_os = "linux")]
pub(in crate::computer_control) async fn request(
    input: Value,
    cancel: deepagent_runtime::CancellationTree,
) -> Result<Value> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut command = tokio::process::Command::new("/usr/bin/python3");
    command
        .env_clear()
        .current_dir("/")
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C.UTF-8");
    for key in [
        "DISPLAY",
        "XAUTHORITY",
        "XDG_SESSION_TYPE",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command
        .args(["-I", "-S", "-c", include_str!("linux.py")])
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CoreError::invalid("Linux computer control requires /usr/bin/python3"))?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let body = serde_json::to_vec(&input)?;
    let exchange = async {
        stdin.write_all(&body).await?;
        drop(stdin);
        let mut bytes = vec![];
        stdout.take(1024 * 1024).read_to_end(&mut bytes).await?;
        Ok::<_, std::io::Error>(bytes)
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        result = tokio::time::timeout(Duration::from_secs(10), exchange) => result.ok().and_then(|v| v.ok()),
    };
    // Always reap before returning the hardware lease, even after cancellation.
    let _ = child.start_kill();
    let _ = child.wait().await;
    let data = result.ok_or_else(|| {
        CoreError::invalid("AT-SPI request interrupted or timed out; do not replay input")
    })?;
    let value: Value = serde_json::from_slice(&data).map_err(|_| {
        CoreError::invalid("Check Python 3, PyGObject, AT-SPI 2 and python-xlib (X11)")
    })?;
    if value.get("error").is_some() {
        return Err(CoreError::invalid("AT-SPI/X11 unavailable or target changed; check accessibility, focus and system dependencies. Do not replay input."));
    }
    Ok(value)
}

#[cfg(target_os = "macos")]
pub(in crate::computer_control) async fn request(
    input: Value,
    cancel: deepagent_runtime::CancellationTree,
) -> Result<Value> {
    use std::ffi::{c_char, c_void, CStr, CString};
    unsafe extern "C" {
        fn da_ax_request(
            body: *const c_char,
            context: *const c_void,
            stopped: extern "C" fn(*const c_void) -> bool,
        ) -> *mut c_char;
        fn da_ax_free(value: *mut c_char);
    }
    extern "C" fn stopped(context: *const c_void) -> bool {
        // The synchronous bridge borrows this stack value only during da_ax_request.
        unsafe { &*context.cast::<deepagent_runtime::CancellationTree>() }.is_cancelled()
    }
    tokio::task::spawn_blocking(move || {
        let data = CString::new(serde_json::to_vec(&input)?).map_err(|_| CoreError::invalid("invalid AX request"))?;
        // The Objective-C bridge returns an owned copy of the JSON, or NULL on failure.
        let ptr = unsafe { da_ax_request(data.as_ptr(), std::ptr::from_ref(&cancel).cast(), stopped) };
        if ptr.is_null() {
            return Err(CoreError::invalid("macOS accessibility unavailable or target changed. Check Privacy & Security > Accessibility and focus. Do not replay input."));
        }
        let parsed = serde_json::from_slice(unsafe { CStr::from_ptr(ptr) }.to_bytes());
        unsafe { da_ax_free(ptr) };
        Ok::<Value, CoreError>(parsed?)
    }).await.map_err(|_| CoreError::other("macOS accessibility worker stopped"))?
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(in crate::computer_control) async fn request(
    _: Value,
    _: deepagent_runtime::CancellationTree,
) -> Result<Value> {
    Err(CoreError::invalid(
        "system accessibility provider unavailable",
    ))
}
