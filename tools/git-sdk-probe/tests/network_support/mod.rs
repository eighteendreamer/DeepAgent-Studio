use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Response, Server};

pub struct HttpFixture {
    pub url: String,
    pub authenticated: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    task: Option<thread::JoinHandle<()>>,
    _root: tempfile::TempDir,
}
impl HttpFixture {
    pub fn set_config(&self, key: &str, value: &str) {
        git2::Repository::open_bare(self._root.path().join("remote.git"))
            .unwrap()
            .config()
            .unwrap()
            .set_str(key, value)
            .unwrap();
    }

    pub fn reference_oid(&self, name: &str) -> Option<git2::Oid> {
        git2::Repository::open_bare(self._root.path().join("remote.git"))
            .unwrap()
            .find_reference(name)
            .ok()
            .and_then(|r| r.target())
    }

    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let bare = git2::Repository::init_bare(root.path().join("remote.git")).unwrap();
        bare.set_head("refs/heads/main").unwrap();
        bare.config()
            .unwrap()
            .set_bool("http.receivepack", true)
            .unwrap();
        bare.config()
            .unwrap()
            .set_str("core.hooksPath", "disabled-fixture-hooks")
            .unwrap();
        drop(bare);
        fs::write(root.path().join("empty-global-config"), "").unwrap();
        let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|p| p.join(if cfg!(windows) { "git.exe" } else { "git" }))
            .find(|p| p.is_file())
            .unwrap();
        let server = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/remote.git", server.server_addr());
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let authenticated = Arc::new(AtomicBool::new(false));
        let record = authenticated.clone();
        let directory = root.path().to_path_buf();
        let task = thread::spawn(move || {
            while !stopping.load(Ordering::SeqCst) {
                let Some(mut request) = server.recv_timeout(Duration::from_millis(100)).unwrap()
                else {
                    continue;
                };
                // Synthetic fixture:fixture credentials, never real user secrets.
                let authorized = request.headers().iter().any(|h| {
                    h.field.equiv("Authorization")
                        && h.value.as_str() == "Basic Zml4dHVyZTpmaXh0dXJl"
                });
                if !authorized {
                    let response = Response::from_data(Vec::<u8>::new())
                        .with_status_code(401)
                        .with_header(
                            Header::from_bytes("WWW-Authenticate", "Basic realm=\"sdk-fixture\"")
                                .unwrap(),
                        );
                    let _ = request.respond(response);
                    continue;
                }
                record.store(true, Ordering::SeqCst);
                let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
                let mut command = Command::new(&git);
                command
                    .arg("http-backend")
                    .current_dir(&directory)
                    .env("GIT_PROJECT_ROOT", &directory)
                    .env("GIT_HTTP_EXPORT_ALL", "1")
                    .env("PATH_INFO", path)
                    .env("QUERY_STRING", query)
                    .env("REQUEST_METHOD", request.method().as_str())
                    .env("REMOTE_USER", "fixture")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", directory.join("empty-global-config"))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                if let Some(header) = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Content-Type"))
                {
                    command.env("CONTENT_TYPE", header.value.as_str());
                }
                let mut body = Vec::new();
                request
                    .as_reader()
                    .take(32 * 1024 * 1024)
                    .read_to_end(&mut body)
                    .unwrap();
                command.env("CONTENT_LENGTH", body.len().to_string());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    command.creation_flags(0x08000000);
                }
                let mut child = command.spawn().unwrap();
                let mut input = child.stdin.take().unwrap();
                let writer = thread::spawn(move || input.write_all(&body));
                let output = child.wait_with_output().unwrap();
                writer.join().unwrap().unwrap();
                assert!(output.status.success(), "reference Git HTTP backend failed");
                let (position, size) = output
                    .stdout
                    .windows(4)
                    .position(|b| b == b"\r\n\r\n")
                    .map(|p| (p, 4))
                    .or_else(|| {
                        output
                            .stdout
                            .windows(2)
                            .position(|b| b == b"\n\n")
                            .map(|p| (p, 2))
                    })
                    .unwrap();
                let mut response = Response::from_data(output.stdout[position + size..].to_vec());
                for line in String::from_utf8_lossy(&output.stdout[..position]).lines() {
                    if let Some((key, value)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("Status") {
                            response = response.with_status_code(
                                value
                                    .split_whitespace()
                                    .next()
                                    .unwrap()
                                    .parse::<u16>()
                                    .unwrap(),
                            );
                        } else {
                            response
                                .add_header(Header::from_bytes(key.trim(), value.trim()).unwrap());
                        }
                    }
                }
                let _ = request.respond(response);
            }
        });
        Self {
            url,
            authenticated,
            stop,
            task: Some(task),
            _root: root,
        }
    }
}
impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(task) = self.task.take() {
            task.join().unwrap();
        }
    }
}

pub fn child(name: &str, url: Option<&str>) {
    let directory = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--include-ignored", "--nocapture"])
        .current_dir(directory.path())
        .env("PATH", "")
        .env("DEEPAGENT_NETWORK_CHILD", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(url) = url {
        command.env("DEEPAGENT_NETWORK_URL", url);
        for name in [
            "http_proxy",
            "HTTP_PROXY",
            "https_proxy",
            "HTTPS_PROXY",
            "all_proxy",
            "ALL_PROXY",
        ] {
            command.env_remove(name);
        }
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("SDK transport child exceeded 45 seconds");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "SDK client failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
