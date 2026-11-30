//! Transactional cache generations for implicit npx installs owned by the host.
//! An interrupted generation is never advertised as reusable. The user's shared
//! npm cache, and explicit NPM_CONFIG_CACHE overrides, are outside this boundary.
use crate::config::{McpServerConfig, NPX_CACHE_ROOT_ENV};
use deepagent_core::{CoreError, Result};
use fs2::FileExt;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

const MARKER: &[u8] = b"deepagent-mcp-npx-cache-v1\n";
const OWNER: &str = ".deepagent-owner";
const READY: &str = ".ready";
const LEASE: &str = ".lease";

pub(super) struct NpxCache {
    path: PathBuf,
    lease: Option<File>,
    ready: bool,
}

fn error(action: &str, cause: std::io::Error) -> CoreError {
    CoreError::other(format!("MCP npx cache {action}: {cause}"))
}

fn marker_matches(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_file()
            && !meta.file_type().is_symlink()
            && meta.len() == MARKER.len() as u64
            && std::fs::read(path).is_ok_and(|bytes| bytes == MARKER)
    })
}

impl NpxCache {
    pub(super) fn acquire(config: &McpServerConfig) -> Result<Option<Self>> {
        if !config.launches_npx()
            || config
                .env
                .keys()
                .any(|key| key.eq_ignore_ascii_case("NPM_CONFIG_CACHE"))
        {
            return Ok(None);
        }
        let Some(root) = config.env.get(NPX_CACHE_ROOT_ENV) else {
            return Ok(None);
        };
        let scope = Self::scope(root, config)?;
        match Self::reuse(&scope)? {
            Some(cache) => Ok(Some(cache)),
            None => Self::fresh(&scope).map(Some),
        }
    }

    fn scope(root: &str, config: &McpServerConfig) -> Result<PathBuf> {
        // Runtime and npm resolution inputs distinguish installations, without
        // storing database credentials or server environment values on disk.
        let inputs = (
            &config.command,
            &config.args,
            &config.cwd,
            config
                .env
                .iter()
                .filter(|(key, _)| {
                    key.eq_ignore_ascii_case("PATH")
                        || key.eq_ignore_ascii_case("DEEPAGENT_NODE")
                        || key.to_ascii_uppercase().starts_with("NPM_CONFIG_")
                })
                .collect::<Vec<_>>(),
        );
        let digest = Sha256::digest(serde_json::to_vec(&inputs)?);
        let scope = Path::new(root).join(format!("{digest:x}"));
        std::fs::create_dir_all(&scope).map_err(|e| error("create scope", e))?;
        let scope = scope
            .canonicalize()
            .map_err(|e| error("resolve scope", e))?;
        Ok(scope)
    }

    fn reuse(scope: &Path) -> Result<Option<Self>> {
        let mut entries = std::fs::read_dir(scope)
            .map_err(|e| error("read generations", e))?
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|e| error("read generation", e))?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("attempt-") || name.starts_with("discard-")) {
                continue;
            }
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(error("inspect generation", e)),
            };
            if !kind.is_dir() {
                continue;
            }
            let path = entry.path();
            if !marker_matches(&path.join(OWNER)) {
                continue;
            }
            let lease_path = path.join(LEASE);
            if !std::fs::symlink_metadata(&lease_path)
                .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
            {
                continue;
            }
            let lease = match OpenOptions::new().read(true).write(true).open(&lease_path) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(error("open lease", e)),
            };
            match lease.try_lock_exclusive() {
                Ok(()) => {}
                Err(e) if e.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                    continue
                }
                Err(e) => return Err(error("lock generation", e)),
            }
            // A concurrent owner may have retired this name while this reader
            // was opening its lease. Never recreate a disappeared generation.
            if !marker_matches(&path.join(OWNER)) {
                continue;
            }
            let ready = marker_matches(&path.join(READY));
            let mut cache = Self {
                path,
                lease: Some(lease),
                ready,
            };
            if ready {
                std::fs::remove_file(cache.path.join(READY))
                    .map_err(|e| error("begin generation reuse", e))?;
                cache.ready = false;
                tracing::debug!("reusing verified MCP npx installation");
                return Ok(Some(cache));
            }
            // A crashed host can leave an unlocked, unpublished generation.
            // Its owner marker and direct scope membership authorize cleanup.
            if let Err(error) = cache.discard() {
                tracing::warn!(%error, "could not retire interrupted MCP npx generation; using a fresh generation");
            }
        }
        Ok(None)
    }

    fn fresh(scope: &Path) -> Result<Self> {
        let stage = tempfile::Builder::new()
            .prefix("attempt-")
            .tempdir_in(scope)
            .map_err(|e| error("create generation", e))?;
        std::fs::write(stage.path().join(OWNER), MARKER)
            .map_err(|e| error("write ownership marker", e))?;
        let lease = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(stage.path().join(LEASE))
            .map_err(|e| error("create lease", e))?;
        lease
            .try_lock_exclusive()
            .map_err(|e| error("lock new generation", e))?;
        tracing::info!("preparing isolated MCP npx installation");
        Ok(Self {
            path: stage.keep(),
            lease: Some(lease),
            ready: false,
        })
    }

    pub(super) fn npm_path(&self) -> Result<PathBuf> {
        // npm Arborist's realpath recursion cannot handle verbatim Windows
        // roots. Verify physical identity before giving npm an ordinary path.
        #[cfg(windows)]
        if let Some(text) = self.path.to_str() {
            let ordinary = text
                .strip_prefix(r"\\?\UNC\")
                .map(|rest| PathBuf::from(format!(r"\\{rest}")))
                .or_else(|| text.strip_prefix(r"\\?\").map(PathBuf::from));
            if let Some(ordinary) = ordinary {
                if ordinary
                    .canonicalize()
                    .map_err(|e| error("verify npm path", e))?
                    != self.path
                {
                    return Err(CoreError::other("MCP npx cache path identity changed"));
                }
                return Ok(ordinary);
            }
        }
        Ok(self.path.clone())
    }

    pub(super) fn is_completed_install(&self) -> bool {
        self.path.join("_npx").read_dir().is_ok_and(|entries| {
            entries
                .filter_map(|e| e.ok())
                .any(|e| e.path().join("package.json").is_file())
        })
    }

    pub(super) fn mark_ready(&mut self) -> Result<()> {
        if !self.ready {
            std::fs::write(self.path.join(READY), MARKER)
                .map_err(|e| error("publish completed installation", e))?;
            self.ready = true;
            tracing::info!("MCP npx installation verified by successful SDK initialization");
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<()> {
        if !self.ready {
            self.discard()
                .map_err(|e| error("discard incomplete installation", e))?;
        }
        Ok(())
    }

    fn discard(&mut self) -> std::io::Result<()> {
        if self.lease.is_none() {
            return Ok(());
        }
        // READY is absent while the lease is held. Release its Windows handle,
        // then retire the name before slow disk cleanup. Other scanners may
        // discard it, but can never adopt an unpublished installation.
        self.lease.take();
        let retired = self
            .path
            .with_file_name(format!("discard-{}", deepagent_core::id::EventId::new()));
        match std::fs::rename(&self.path, &retired) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        }
        let cleanup = move || {
            if let Err(error) = std::fs::remove_dir_all(&retired) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(%error, "could not delete retired MCP npx installation");
                }
            }
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            // The job owns a retired directory, never a live server/process.
            // Disk cleanup must not consume the process shutdown deadline.
            runtime.spawn_blocking(cleanup);
        } else {
            cleanup();
        }
        Ok(())
    }
}

impl Drop for NpxCache {
    fn drop(&mut self) {
        if !self.ready {
            if let Err(error) = self.discard() {
                tracing::warn!(%error, "could not discard incomplete MCP npx generation");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn npm_receives_an_ordinary_path_with_the_same_physical_identity() {
        let root = tempfile::tempdir().unwrap();
        let config: McpServerConfig = serde_json::from_value(serde_json::json!({
            "command":"npx", "env":{"DEEPAGENT_MCP_NPX_CACHE_ROOT":root.path()}
        }))
        .unwrap();
        let cache = NpxCache::acquire(&config).unwrap().unwrap();
        let path = cache.npm_path().unwrap();
        assert!(!path.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(path.canonicalize().unwrap(), cache.path);
        cache.finish().unwrap();
    }

    #[test]
    fn abandoned_install_is_recovered_without_removing_unowned_directories() {
        let root = tempfile::tempdir().unwrap();
        let config: McpServerConfig = serde_json::from_value(serde_json::json!({
            "command":"npx", "args":["-y","fixture@1.0.0"],
            "env":{"DEEPAGENT_MCP_NPX_CACHE_ROOT":root.path()}
        }))
        .unwrap();
        let mut abandoned = NpxCache::acquire(&config).unwrap().unwrap();
        let path = abandoned.path.clone();
        let unowned = path.parent().unwrap().join("attempt-unowned");
        std::fs::create_dir(&unowned).unwrap();
        std::fs::write(unowned.join("keep"), b"unrelated").unwrap();
        // Model an exited host: its filesystem remains, OS file locks do not.
        abandoned.lease.take();
        std::mem::forget(abandoned);
        let recovered = NpxCache::acquire(&config).unwrap().unwrap();
        assert!(!path.exists());
        assert!(unowned.join("keep").is_file());
        recovered.finish().unwrap();
    }
}
