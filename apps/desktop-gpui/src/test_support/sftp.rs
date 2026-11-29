//! Read-only in-memory SFTP protocol fixture. No host paths or process execution.
use super::ssh_terminal::Counts;
use russh_sftp::protocol::{Attrs, File, FileAttributes, Handle, Name, Status, StatusCode};
use std::{collections::HashMap, sync::Arc};
pub struct Files {
    handles: HashMap<String, usize>,
    counts: Arc<Counts>,
}
impl Files {
    pub fn new(counts: Arc<Counts>) -> Self {
        Self {
            handles: HashMap::new(),
            counts,
        }
    }
}
fn directory(path: &str) -> bool {
    matches!(
        path,
        "/" | "/home" | "/home/fixture" | "/home/fixture/目录" | "/many" | "/slow"
    )
}
impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;
    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }
    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        if path == "/denied" {
            return Err(StatusCode::PermissionDenied);
        }
        let path = if path == "." { "/home/fixture" } else { &path };
        if !directory(path) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Name {
            id,
            files: vec![File::dummy(path)],
        })
    }
    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.lstat(id, path).await
    }
    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        if !directory(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Attrs {
            id,
            attrs: FileAttributes {
                permissions: Some(0o040755),
                ..Default::default()
            },
        })
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        if !directory(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        self.counts
            .file_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if path == "/slow" {
            self.counts
                .slow_read_started
                .store(true, std::sync::atomic::Ordering::Release);
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        self.handles.insert(path.clone(), 0);
        Ok(Handle { id, handle: path })
    }
    async fn readdir(&mut self, id: u32, handle: String) -> Result<Name, Self::Error> {
        let sent = self
            .handles
            .get_mut(&handle)
            .ok_or(StatusCode::NoSuchFile)?;
        let start = *sent;
        let total = if handle == "/many" { 10000 } else { 1 };
        if start >= total {
            return Err(StatusCode::Eof);
        }
        *sent += if handle == "/many" { 128 } else { 1 };
        let entry = |name: String, mode, size| File {
            filename: name,
            longname: String::new(),
            attrs: FileAttributes {
                permissions: Some(mode),
                size: Some(size),
                mtime: Some(1700000000),
                ..Default::default()
            },
        };
        let files = match handle.as_str() {
            "/home/fixture" => vec![
                entry("目录".into(), 0o040755, 0),
                entry("中文.txt".into(), 0o100644, 3),
                entry("长名称-".repeat(15) + ".txt", 0o100644, u64::MAX),
                entry("link".into(), 0o120777, 0),
            ],
            "/" => vec![entry("home".into(), 0o040755, 0)],
            "/home" => vec![entry("fixture".into(), 0o040755, 0)],
            "/many" => (start..(start + 128).min(10000))
                .map(|i| entry(format!("file-{i:05}.txt"), 0o100644, i as u64))
                .collect(),
            _ => vec![],
        };
        Ok(Name { id, files })
    }
    async fn close(&mut self, id: u32, handle: String) -> Result<Status, Self::Error> {
        self.handles.remove(&handle).ok_or(StatusCode::NoSuchFile)?;
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}
