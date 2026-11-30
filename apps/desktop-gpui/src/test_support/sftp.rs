//! In-memory SFTP protocol fixture. No host paths or process execution.
use super::ssh_terminal::Counts;
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
};
use std::{collections::HashMap, sync::Arc};
pub struct Files {
    handles: HashMap<String, usize>,
    counts: Arc<Counts>,
    files: HashMap<String, String>,
    next: usize,
}
impl Files {
    pub fn new(counts: Arc<Counts>) -> Self {
        counts
            .memory_files
            .lock()
            .unwrap()
            .entry("/home/fixture/中文.txt".into())
            .or_insert_with(|| b"abc".to_vec());
        Self {
            handles: HashMap::new(),
            counts,
            files: HashMap::new(),
            next: 0,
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
        if !directory(path)
            && !self.counts.memory_dirs.lock().unwrap().contains(path)
            && !self.counts.memory_files.lock().unwrap().contains_key(path)
        {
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
        let size = self
            .counts
            .memory_files
            .lock()
            .unwrap()
            .get(&path)
            .map(|v| v.len() as u64);
        let mode = if directory(&path) || self.counts.memory_dirs.lock().unwrap().contains(&path) {
            0o040755
        } else if size.is_some() {
            0o100644
        } else if path == "/home/fixture/link" {
            0o120777
        } else {
            return Err(StatusCode::NoSuchFile);
        };
        Ok(Attrs {
            id,
            attrs: FileAttributes {
                permissions: Some(
                    self.counts
                        .memory_modes
                        .lock()
                        .unwrap()
                        .get(&path)
                        .copied()
                        .unwrap_or(mode),
                ),
                size,
                mtime: Some(1700000000),
                ..Default::default()
            },
        })
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        if !directory(&path) && !self.counts.memory_dirs.lock().unwrap().contains(&path) {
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
        let mut files = match handle.as_str() {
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
        if handle != "/many" {
            let parent = format!("{}/", handle.trim_end_matches('/'));
            for (path, bytes) in self.counts.memory_files.lock().unwrap().iter() {
                if let Some(name) = path
                    .strip_prefix(&parent)
                    .filter(|name| !name.is_empty() && !name.contains('/'))
                {
                    if !files.iter().any(|f| f.filename == name) {
                        files.push(entry(name.into(), 0o100644, bytes.len() as u64));
                    }
                }
            }
            for path in self.counts.memory_dirs.lock().unwrap().iter() {
                if let Some(name) = path
                    .strip_prefix(&parent)
                    .filter(|name| !name.is_empty() && !name.contains('/'))
                {
                    if !files.iter().any(|f| f.filename == name) {
                        files.push(entry(name.into(), 0o040755, 0));
                    }
                }
            }
        }
        Ok(Name { id, files })
    }
    async fn close(&mut self, id: u32, handle: String) -> Result<Status, Self::Error> {
        if self.handles.remove(&handle).is_none() && self.files.remove(&handle).is_none() {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        let mut files = self.counts.memory_files.lock().unwrap();
        if !files.contains_key(&path) && !flags.contains(OpenFlags::CREATE) {
            return Err(StatusCode::NoSuchFile);
        }
        if files.contains_key(&path) && flags.contains(OpenFlags::EXCLUDE) {
            return Err(StatusCode::Failure);
        }
        let bytes = files.entry(path.clone()).or_default();
        if flags.contains(OpenFlags::TRUNCATE) {
            bytes.clear();
        }
        self.next += 1;
        let handle = format!("file-{}", self.next);
        self.files.insert(handle.clone(), path);
        Ok(Handle { id, handle })
    }
    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let path = self.files.get(&handle).ok_or(StatusCode::NoSuchFile)?;
        let files = self.counts.memory_files.lock().unwrap();
        let bytes = files.get(path).ok_or(StatusCode::NoSuchFile)?;
        let offset = usize::try_from(offset).map_err(|_| StatusCode::Failure)?;
        if offset >= bytes.len() {
            return Err(StatusCode::Eof);
        }
        Ok(Data {
            id,
            data: bytes[offset..bytes.len().min(offset.saturating_add(len as usize))].to_vec(),
        })
    }
    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        self.counts
            .writes_started
            .store(true, std::sync::atomic::Ordering::Release);
        while self
            .counts
            .pause_writes
            .load(std::sync::atomic::Ordering::Acquire)
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let path = self.files.get(&handle).ok_or(StatusCode::NoSuchFile)?;
        let mut files = self.counts.memory_files.lock().unwrap();
        let bytes = files.get_mut(path).ok_or(StatusCode::NoSuchFile)?;
        let offset = usize::try_from(offset).map_err(|_| StatusCode::Failure)?;
        let end = offset
            .checked_add(data.len())
            .filter(|n| *n <= 4 * 1024 * 1024)
            .ok_or(StatusCode::Failure)?;
        bytes.resize(bytes.len().max(end), 0);
        bytes[offset..end].copy_from_slice(&data);
        Ok(ok(id))
    }
    async fn fstat(&mut self, id: u32, handle: String) -> Result<Attrs, Self::Error> {
        let path = self
            .files
            .get(&handle)
            .ok_or(StatusCode::NoSuchFile)?
            .clone();
        self.lstat(id, path).await
    }
    async fn rename(&mut self, id: u32, old: String, new: String) -> Result<Status, Self::Error> {
        let mut files = self.counts.memory_files.lock().unwrap();
        let mut dirs = self.counts.memory_dirs.lock().unwrap();
        if files.contains_key(&new) || dirs.contains(&new) {
            return Err(StatusCode::Failure);
        }
        if let Some(bytes) = files.remove(&old) {
            files.insert(new, bytes);
            return Ok(ok(id));
        }
        if !dirs.remove(&old) {
            return Err(StatusCode::NoSuchFile);
        }
        dirs.insert(new.clone());
        let prefix = format!("{old}/");
        let moved = files
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect::<Vec<_>>();
        for path in moved {
            let bytes = files.remove(&path).unwrap();
            files.insert(format!("{new}/{}", &path[prefix.len()..]), bytes);
        }
        let moved = dirs
            .iter()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect::<Vec<_>>();
        for path in moved {
            dirs.remove(&path);
            dirs.insert(format!("{new}/{}", &path[prefix.len()..]));
        }
        Ok(ok(id))
    }
    async fn remove(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        self.counts
            .memory_files
            .lock()
            .unwrap()
            .remove(&path)
            .ok_or(StatusCode::NoSuchFile)?;
        Ok(ok(id))
    }
    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let mut dirs = self.counts.memory_dirs.lock().unwrap();
        if directory(&path) || !dirs.insert(path) {
            return Err(StatusCode::Failure);
        }
        Ok(ok(id))
    }
    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        let prefix = format!("{path}/");
        if self
            .counts
            .memory_files
            .lock()
            .unwrap()
            .keys()
            .any(|p| p.starts_with(&prefix))
            || self
                .counts
                .memory_dirs
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.starts_with(&prefix))
        {
            return Err(StatusCode::Failure);
        }
        if !self.counts.memory_dirs.lock().unwrap().remove(&path) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(ok(id))
    }
    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let mut mode = self
            .lstat(id, path.clone())
            .await?
            .attrs
            .permissions
            .unwrap();
        if let Some(bits) = attrs.permissions {
            mode = (mode & !0o7777) | (bits & 0o7777);
        }
        self.counts.memory_modes.lock().unwrap().insert(path, mode);
        Ok(ok(id))
    }
}
fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}
