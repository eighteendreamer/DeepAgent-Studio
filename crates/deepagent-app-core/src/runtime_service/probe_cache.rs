//! Version discovery hints, shared by every SDK resolver and catalog probe.
//!
//! Resolution still visits current project/PATH/managed candidates each time.
//! Managed binary identities can reuse disk hints. External launchers must be
//! checked once per host: their target/config can change without changing the
//! launcher itself. Warm resolutions still share the in-memory probe result.

use super::{probe_runtime_version, version_matches, InspectedRuntime};
use crate::atomic_file::write_file_atomically;
use deepagent_knowledge::file_lock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

// v1 could cache version text from a failed shim invocation as a valid runtime.
const SCHEMA_VERSION: u32 = 2;
const MAX_RECORD_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExecutableIdentity {
    canonical_path: PathBuf,
    length: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    readonly: bool,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(unix)]
    mode: u32,
}

impl ExecutableIdentity {
    fn capture(path: &Path) -> Option<Self> {
        let canonical_path = std::fs::canonicalize(path).ok()?;
        let metadata = std::fs::metadata(&canonical_path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Some(Self {
            canonical_path,
            length: metadata.len(),
            modified: metadata.modified().ok()?,
            created: metadata.created().ok(),
            readonly: metadata.permissions().readonly(),
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
            #[cfg(unix)]
            mode: metadata.mode(),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct ProbeRecord {
    schema_version: u32,
    executable: ExecutableIdentity,
    version: String,
    #[serde(default)]
    failed_at: Option<SystemTime>,
}

impl ProbeRecord {
    fn usable(&self) -> bool {
        !self.version.is_empty()
            || self.failed_at.is_some_and(|time| {
                time.elapsed()
                    .is_ok_and(|elapsed| elapsed < std::time::Duration::from_secs(60))
            })
    }
    fn result(&self) -> Option<String> {
        (!self.version.is_empty()).then(|| self.version.clone())
    }
}

pub(super) struct RuntimeProbeCache {
    directory: PathBuf,
    /// Also joins concurrent first probes. Never shared with run-owned objects.
    entries: Mutex<HashMap<(PathBuf, bool), ProbeRecord>>,
    gates: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
}

impl RuntimeProbeCache {
    /// Reuse the staging probe only after the installed binary matches its digest.
    pub(super) fn accept_install(&self, path: &Path, hash: &str, version: &str) -> bool {
        let Some(identity) = ExecutableIdentity::capture(path) else {
            return false;
        };
        if super::sha256_file(path).ok().as_deref() != Some(hash)
            || ExecutableIdentity::capture(path).as_ref() != Some(&identity)
        {
            return false;
        }
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                (identity.canonical_path.clone(), true),
                ProbeRecord {
                    schema_version: SCHEMA_VERSION,
                    executable: identity,
                    version: version.to_owned(),
                    failed_at: None,
                },
            );
        true
    }

    pub(super) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            entries: Mutex::new(HashMap::new()),
            gates: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn inspect(
        &self,
        executable: &Path,
        requirement: &Option<String>,
    ) -> Option<InspectedRuntime> {
        self.inspect_mode(executable, requirement, true)
    }

    pub(super) fn inspect_local(
        &self,
        executable: &Path,
        requirement: &Option<String>,
    ) -> Option<InspectedRuntime> {
        self.inspect_mode(executable, requirement, false)
    }

    fn inspect_mode(
        &self,
        executable: &Path,
        requirement: &Option<String>,
        allow_disk: bool,
    ) -> Option<InspectedRuntime> {
        let version = self.version(executable, allow_disk)?;
        version_matches(&version, requirement.as_deref()).then(|| InspectedRuntime {
            executable: executable.to_path_buf(),
            version,
        })
    }

    /// An observation must never trigger a cache fill, a lock file or a process.
    /// A cached failure is distinct from a candidate that has not been probed.
    pub(super) fn known_version(&self, executable: &Path, managed: bool) -> Option<Option<String>> {
        let identity = ExecutableIdentity::capture(executable)?;
        self.cached(&identity, managed)
    }

    fn cached(&self, identity: &ExecutableIdentity, managed: bool) -> Option<Option<String>> {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(identity.canonical_path.clone(), managed))
            .filter(|record| &record.executable == identity && record.usable())
            .map(ProbeRecord::result)
    }

    fn version(&self, executable: &Path, allow_disk: bool) -> Option<String> {
        if !executable.is_file() {
            return None;
        }
        let Some(identity) = ExecutableIdentity::capture(executable) else {
            // Some filesystems cannot provide a stable timestamp. Preserve the
            // resolver's previous behavior rather than reusing an unsafe hint.
            return probe_runtime_version(executable);
        };
        let gate = self
            .gates
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(identity.canonical_path.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        // Slow probes share only their own executable's gate. Cached SDK reads
        // never queue behind a different broken version-manager wrapper.
        let _gate = gate.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(result) = self.cached(&identity, allow_disk) {
            return result;
        }
        let digest = Sha256::digest(identity.canonical_path.as_os_str().as_encoded_bytes());
        let path = self.directory.join(format!("{digest:x}.json"));
        if let Some(record) = allow_disk.then(|| read_record(&path, &identity)).flatten() {
            let version = record.result();
            self.entries
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert((identity.canonical_path, allow_disk), record);
            return version;
        }

        // A record per executable avoids lost updates between hosts resolving
        // different projects. Recheck after the lock: another host may be done.
        let guard = match file_lock::acquire(
            &file_lock::sidecar(&path),
            file_lock::WAIT,
            "runtime version probe",
        ) {
            Ok(guard) => Some(guard),
            Err(error) => {
                tracing::warn!(%error, "runtime probe persistence unavailable; probing locally");
                None
            }
        };
        if guard.is_some() && allow_disk {
            if let Some(record) = read_record(&path, &identity) {
                let version = record.result();
                self.entries
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert((identity.canonical_path, allow_disk), record);
                return version;
            }
        }
        let started = std::time::Instant::now();
        let version = probe_runtime_version(executable);
        if ExecutableIdentity::capture(executable).as_ref() != Some(&identity) {
            tracing::warn!("runtime executable changed during version probe; discarding result");
            return None;
        }
        let record = ProbeRecord {
            schema_version: SCHEMA_VERSION,
            executable: identity,
            version: version.clone().unwrap_or_default(),
            failed_at: version.is_none().then(SystemTime::now),
        };
        if guard.is_some() {
            let result = serde_json::to_vec(&record)
                .map_err(deepagent_core::error::CoreError::from)
                .and_then(|bytes| write_file_atomically(&path, &bytes));
            if let Err(error) = result {
                tracing::warn!(%error, "failed to persist runtime version; retaining in-memory hint");
            }
        }
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis(),
            "runtime version probed"
        );
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                (record.executable.canonical_path.clone(), allow_disk),
                record,
            );
        version
    }
}

fn read_record(path: &Path, identity: &ExecutableIdentity) -> Option<ProbeRecord> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(%error, "failed to read runtime version record; probing again");
            return None;
        }
    };
    let record: ProbeRecord = match serde_json::from_reader(file.take(MAX_RECORD_BYTES)) {
        Ok(record) => record,
        Err(error) => {
            tracing::warn!(%error, "invalid runtime version record; probing again");
            return None;
        }
    };
    (record.schema_version == SCHEMA_VERSION && record.executable == *identity && record.usable())
        .then_some(record)
}
