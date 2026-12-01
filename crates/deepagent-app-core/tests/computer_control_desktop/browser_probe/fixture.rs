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

pub(super) fn browser_children(parent: u32) -> Vec<OwnedProcess> {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    assert_ne!(snapshot, INVALID_HANDLE_VALUE);
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.cast()) };
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of_val(&entry) as u32;
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle().cast(), &mut entry) };
    while more != 0 {
        let length = entry
            .szExeFile
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
        if entry.th32ParentProcessID == parent
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "msedge.exe" | "chrome.exe"
            )
        {
            found.push(OwnedProcess::witness(entry.th32ProcessID));
        }
        more = unsafe { Process32NextW(snapshot.as_raw_handle().cast(), &mut entry) };
    }
    found
}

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
    generation: Arc<AtomicUsize>,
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
        let generation = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let state = state.clone();
            let reads = reads.clone();
            let generation = generation.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            serve(stream, &state, &reads, &generation, redirect.as_deref())
                        }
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
            generation,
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

    pub fn reload(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub async fn until(&self, predicate: impl Fn(&Value) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !predicate(&self.state()) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "loopback oracle (page reads={}): {}",
                self.page_reads(),
                self.state()
            )
        });
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn serve(
    mut stream: TcpStream,
    state: &Mutex<Value>,
    reads: &AtomicUsize,
    generation: &AtomicUsize,
    redirect: Option<&str>,
) {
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
        ("200 OK", String::new(), "ok".to_owned())
    } else if route.starts_with("GET /redirect ") {
        (
            "302 Found",
            format!("Location: {}\r\n", redirect.unwrap()),
            "redirect".to_owned(),
        )
    } else if route.starts_with("GET /page ") || route.starts_with("GET /popup ") {
        reads.fetch_add(1, Ordering::Relaxed);
        (
            "200 OK",
            String::new(),
            PAGE.replace(
                "__P3_GENERATION__",
                &generation.load(Ordering::SeqCst).to_string(),
            ),
        )
    } else if route.starts_with("GET /links ") {
        ("200 OK", String::new(), format!(
            "<!doctype html><title>P3 links</title><a aria-label='P3 new tab' href='/page' target='_blank'>Open tab</a><a aria-label='P3 foreign tab' href='{}' target='_blank'>Foreign tab</a><button aria-label='P3 new window' onclick=\"window.open('/popup','p3-owned-popup','popup,width=500,height=400')\">Open window</button>",
            redirect.as_deref().unwrap_or("/foreign")
        ))
    } else if route.starts_with("GET /frames ") {
        let src = redirect.expect("frame fixture requires a selected synthetic destination");
        (
            "200 OK",
            String::new(),
            format!(
                "{}<iframe title='external frame' src='{src}'></iframe>",
                PAGE.replace("__P3_GENERATION__", "0")
            ),
        )
    } else if route.starts_with("GET /foreign ") {
        reads.fetch_add(1, Ordering::Relaxed);
        ("200 OK", String::new(), "<!doctype html><title>foreign</title><body style='margin:0;background:rgb(215,25,32)'><p>P3_FOREIGN_FRAME_CANARY</p><button aria-label='P3_FOREIGN_ACTION'>Forbidden</button></body>".to_owned())
    } else if route.starts_with("GET /generation ") {
        (
            "200 OK",
            String::new(),
            generation.load(Ordering::SeqCst).to_string(),
        )
    } else {
        ("404 Not Found", String::new(), "missing".to_owned())
    };
    let response = format!("HTTP/1.1 {status}\r\n{extra}Content-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}", body.len());
    let _ = stream.write_all(response.as_bytes());
}

const PAGE: &str = r#"<!doctype html><html><meta charset="utf-8"><title>P3 owned fixture</title>
<button aria-label="P3 increment" id="increment">Increment</button>
<input aria-label="P3 input" id="entry"><p id="count">0</p>
<script>
let clicks=0; const generation=__P3_GENERATION__;
const entry=document.getElementById('entry'), count=document.getElementById('count');
let pending=Promise.resolve();
function report(){ const body=JSON.stringify({ready:true,clicks,text:entry.value,generation});
pending=pending.then(()=>fetch('/event',{method:'POST',body})); }
document.getElementById('increment').onclick=()=>{count.textContent=++clicks;report();};
entry.oninput=report;report();
setInterval(async()=>{const current=Number(await fetch('/generation').then(r=>r.text()));
if(current!==generation)location.reload();},100);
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
