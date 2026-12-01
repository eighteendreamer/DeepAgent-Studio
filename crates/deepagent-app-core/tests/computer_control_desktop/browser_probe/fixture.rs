//! Local test design: independent HTTP event oracle, never a user's page or browser.
use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{atomic::AtomicBool, Mutex},
};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
};

pub(super) struct OwnedProcess(OwnedHandle);

impl OwnedProcess {
    // Call only with the PID just returned by our private Driver's isolated launch.
    // Hold the handle so PID reuse cannot make the cleanup assertion pass falsely.
    pub fn witness(pid: u32) -> Self {
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null(), "owned browser process witness");
        Self(unsafe { OwnedHandle::from_raw_handle(handle.cast()) })
    }

    pub fn exited(&self) -> bool {
        unsafe { WaitForSingleObject(self.0.as_raw_handle().cast(), 0) == WAIT_OBJECT_0 }
    }
}

pub(super) struct Server {
    pub origin: String,
    state: Arc<Mutex<Value>>,
    reads: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    pub fn start(redirect: Option<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(json!({"ready": false, "clicks": 0, "text": ""})));
        let reads = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let state = state.clone();
            let reads = reads.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => serve(stream, &state, &reads, redirect.as_deref()),
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(error) => panic!("loopback fixture accept: {error}"),
                    }
                }
            })
        };
        Self {
            origin,
            state,
            reads,
            stop,
            thread: Some(thread),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }
    pub fn state(&self) -> Value {
        self.state.lock().unwrap().clone()
    }
    pub fn page_reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }

    pub async fn until(&self, predicate: impl Fn(&Value) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !predicate(&self.state()) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("loopback oracle: {}", self.state()));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn serve(mut stream: TcpStream, state: &Mutex<Value>, reads: &AtomicUsize, redirect: Option<&str>) {
    stream
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];
    let header_end = loop {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
        }
        if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
            break end + 4;
        }
        if bytes.len() > 16 * 1024 {
            return;
        }
    };
    let header = String::from_utf8_lossy(&bytes[..header_end]);
    let route = header.lines().next().unwrap_or_default().to_owned();
    let length = header
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    if length > 4096 {
        return;
    }
    while bytes.len() < header_end + length {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(n) => bytes.extend_from_slice(&buffer[..n]),
        }
    }
    let (status, extra, body) = if route.starts_with("POST /event ") {
        if let Ok(value) = serde_json::from_slice::<Value>(&bytes[header_end..header_end + length])
        {
            *state.lock().unwrap() = value;
        }
        ("200 OK", String::new(), "ok")
    } else if route.starts_with("GET /redirect ") {
        (
            "302 Found",
            format!("Location: {}\r\n", redirect.unwrap()),
            "redirect",
        )
    } else if route.starts_with("GET /page ") {
        reads.fetch_add(1, Ordering::Relaxed);
        ("200 OK", String::new(), PAGE)
    } else {
        ("404 Not Found", String::new(), "missing")
    };
    let response = format!("HTTP/1.1 {status}\r\n{extra}Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}", body.len());
    let _ = stream.write_all(response.as_bytes());
}

const PAGE: &str = r#"<!doctype html><html><meta charset="utf-8"><title>P3 owned fixture</title>
<button aria-label="P3 increment" id="increment">Increment</button>
<input aria-label="P3 input" id="entry"><p id="count">0</p>
<script>
let clicks=0;
const entry=document.getElementById('entry'), count=document.getElementById('count');
let pending=Promise.resolve();
function report(){ const body=JSON.stringify({ready:true,clicks,text:entry.value});
pending=pending.then(()=>fetch('/event',{method:'POST',body})); }
document.getElementById('increment').onclick=()=>{count.textContent=++clicks;report();};
entry.oninput=report;report();
</script></html>"#;

pub(super) fn windows(pid: u32) -> Vec<u64> {
    struct Selection {
        pid: u32,
        windows: Vec<u64>,
    }
    unsafe extern "system" fn select(window: HWND, parameter: LPARAM) -> BOOL {
        let selection = &mut *(parameter as *mut Selection);
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner == selection.pid && IsWindowVisible(window) != 0 {
            selection.windows.push(window as usize as u64);
        }
        1
    }
    let mut selection = Selection {
        pid,
        windows: Vec::new(),
    };
    assert_ne!(
        unsafe { EnumWindows(Some(select), &mut selection as *mut _ as LPARAM) },
        0
    );
    selection.windows
}
