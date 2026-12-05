use super::{
    FetchRequest, FetchResult, NetworkError, NetworkResult, PushRequest, PushResult,
    RequestEnvelope, Response, MAX_REQUEST, MAX_RESPONSE, VERSION, WORKER_FLAG,
};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub struct NetworkWorker {
    executable: PathBuf,
    timeout: Duration,
}

impl NetworkWorker {
    pub fn ssh_host(
        &self,
        request: &super::SshHostRequest,
        cancel: &AtomicBool,
    ) -> Result<super::SshHostInfo, NetworkError> {
        match self.execute("ssh_host", &request.project_path, request, cancel)? {
            NetworkResult::SshHost(result) => Ok(result),
            _ => Err("unexpected Git worker result".into()),
        }
    }
    pub fn new(executable: PathBuf, timeout: Duration) -> Self {
        Self {
            executable,
            timeout,
        }
    }

    pub fn current(timeout: Duration) -> Result<Self, NetworkError> {
        let executable = std::env::current_exe().map_err(|_| "cannot locate Git worker host")?;
        Ok(Self::new(executable, timeout))
    }

    /// Blocking: callers must use their existing blocking executor. The deadline
    /// covers the complete operation, including a peer that never sends bytes.
    pub fn fetch(
        &self,
        request: &FetchRequest,
        cancel: &AtomicBool,
    ) -> Result<FetchResult, NetworkError> {
        match self.execute("fetch", &request.project_path, request, cancel)? {
            NetworkResult::Fetch(result) => Ok(result),
            _ => Err("unexpected Git worker result".into()),
        }
    }

    pub fn push(
        &self,
        request: &PushRequest,
        cancel: &AtomicBool,
    ) -> Result<PushResult, NetworkError> {
        match self.execute("push", &request.project_path, request, cancel)? {
            NetworkResult::Push(result) => Ok(result),
            _ => Err("unexpected Git worker result".into()),
        }
    }

    fn execute<T: serde::Serialize>(
        &self,
        operation: &'static str,
        path: &std::path::Path,
        request: &T,
        cancel: &AtomicBool,
    ) -> Result<NetworkResult, NetworkError> {
        if cancel.load(Ordering::Acquire) {
            return Err(format!("Git {operation} canceled").into());
        }
        if self.timeout.is_zero() {
            return Err(format!("Git {operation} timed out").into());
        }
        if !path.is_absolute() {
            return Err("Git network request requires an absolute project path".into());
        }
        let bytes = serde_json::to_vec(&RequestEnvelope { operation, request })
            .map_err(|_| "cannot encode Git network request")?;
        if bytes.len() > MAX_REQUEST {
            return Err("Git network request exceeds size limit".into());
        }
        let _mutation = crate::GitContextMutation::new(path);
        let mut command = Command::new(&self.executable);
        command
            .arg(WORKER_FLAG)
            .current_dir(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // The worker has no subprocess-based features. Empty PATH also
            // prevents an accidental future dependence on an installed Git.
            .env("PATH", "")
            .env("GIT_TERMINAL_PROMPT", "0");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let started = Instant::now();
        let mut child = OwnedChild(
            command
                .spawn()
                .map_err(|_| "cannot start Git network worker")?,
        );
        let mut stdin = child.0.stdin.take().ok_or("Git worker input unavailable")?;
        let stdout = child
            .0
            .stdout
            .take()
            .ok_or("Git worker output unavailable")?;
        let writer = thread::spawn(move || stdin.write_all(&bytes));
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .take((MAX_RESPONSE + 1) as u64)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        });
        let outcome = loop {
            if cancel.load(Ordering::Acquire) {
                break Err(format!("Git {operation} canceled"));
            }
            if started.elapsed() >= self.timeout {
                break Err(format!("Git {operation} timed out; worker terminated"));
            }
            match child.0.try_wait() {
                Ok(Some(status)) if status.success() => break Ok(()),
                Ok(Some(_)) => break Err("Git network worker failed".into()),
                Err(_) => break Err("cannot wait for Git network worker".into()),
                Ok(None) => thread::sleep(Duration::from_millis(20)),
            }
        };
        // Kill and reap on errors before joining pipe readers/writers. The
        // worker invokes no descendants; no background operation outlives this.
        drop(child);
        let written = writer.join();
        let output = reader.join();
        outcome.map_err(|message| {
            if operation == "push" {
                NetworkError::Failed(format!(
                    "{message}; remote push outcome may be unknown, verify remote before retrying"
                ))
            } else {
                NetworkError::Failed(message)
            }
        })?;
        written
            .map_err(|_| "Git worker input failed")?
            .map_err(|_| "Git worker input failed")?;
        let bytes = output
            .map_err(|_| "Git worker output failed")?
            .map_err(|_| "Git worker output failed")?;
        if bytes.len() > MAX_RESPONSE {
            return Err("Git worker response exceeds size limit".into());
        }
        let response: Response =
            serde_json::from_slice(&bytes).map_err(|_| "invalid Git worker response")?;
        if response.version != VERSION {
            return Err("unsupported Git worker response version".into());
        }
        match (response.result, response.error) {
            (Some(result), None) => Ok(result),
            (None, Some(error)) => Err(error),
            _ => Err("invalid Git worker outcome".into()),
        }
    }
}

struct OwnedChild(Child);
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
