//! The workspace switch only governs app-provided Node and Python fallbacks.
use super::*;
use serde::Serialize;
use std::sync::atomic::Ordering;

pub(super) fn node_requirement() -> RuntimeRequirement {
    RuntimeRequirement::prefer_local(RuntimeKind::Node, ">=20.19")
}

pub(super) fn requirements() -> [RuntimeRequirement; 3] {
    [
        node_requirement(),
        RuntimeRequirement::prefer_local(RuntimeKind::Python, ">=3.11"),
        RuntimeRequirement::prefer_local(RuntimeKind::Java, ">=17"),
    ]
}

impl RuntimeEntry {
    pub(super) fn is_workspace_tool(&self) -> bool {
        [RuntimeKind::Node, RuntimeKind::Python]
            .iter()
            .any(|kind| self.capability == kind.command() || self.id == kind.managed_id())
    }
}

#[derive(Serialize, Debug)]
pub struct WorkspaceTools {
    pub enabled: bool,
    pub tools: Vec<ToolStatus>,
    pub free_bytes: Option<u64>,
    pub writable: Option<bool>,
    pub companions: BTreeMap<String, Option<String>>,
    pub dependents: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Serialize, Debug)]
pub struct ToolStatus {
    pub id: String,
    pub name: String,
    pub capability: String,
    pub requirement: String,
    pub target: String,
    pub size_bytes: u64,
    pub available: bool,
    pub version: Option<String>,
    pub source: &'static str,
    pub managed: &'static str,
    pub path_conflict: bool,
    pub busy: bool,
}

const MANIFEST: &str = ".deepagent-files.json";

// Only compare files shipped in the verified archive. Extra files (e.g. pyc)
// should not invalidate the installation. Never follow links out of the SDK.
fn files(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
    for item in std::fs::read_dir(dir).map_err(io_error)? {
        let item = item.map_err(io_error)?;
        let ty = item.file_type().map_err(io_error)?;
        let path = item.path();
        if ty.is_dir() {
            files(root, &path, out)?;
        } else if ty.is_file() || ty.is_symlink() {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(relative, digest(&path)?);
        }
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> CoreError {
    CoreError::Persistence(format!("workspace tools: {error}"))
}

fn digest(path: &Path) -> Result<String> {
    if path.is_symlink() {
        return Ok(format!(
            "link:{}",
            std::fs::read_link(path).map_err(io_error)?.display()
        ));
    }
    sha256_file(path)
}

fn verify_files(dir: &Path, probe: &str) -> Result<bool> {
    let root = dir.canonicalize().map_err(io_error)?;
    let manifest = dir.join(MANIFEST);
    if !manifest.try_exists().map_err(io_error)? {
        return Ok(false);
    }
    let entries: BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(manifest).map_err(io_error)?)?;
    if !entries
        .keys()
        .any(|path| Path::new(path) == Path::new(probe))
    {
        return Err(CoreError::invalid(
            "workspace tool probe missing from manifest",
        ));
    }
    for (name, expected) in entries {
        let path = root.join(name);
        if !path.canonicalize().map_err(io_error)?.starts_with(&root) || digest(&path)? != expected
        {
            return Err(CoreError::invalid("workspace tool integrity mismatch"));
        }
    }
    Ok(true)
}

impl RuntimeService {
    pub fn workspace_tools_enabled(&self) -> bool {
        self.workspace_enabled.load(Ordering::Acquire)
    }

    pub fn apply_workspace_tools_enabled(&self, enabled: bool) {
        self.workspace_enabled.store(enabled, Ordering::Release);
    }

    pub fn update_workspace_tools(
        &self,
        settings: &crate::SettingsService,
        enabled: bool,
    ) -> Result<()> {
        let _change = self
            .workspace_change
            .lock()
            .map_err(|_| CoreError::other("workspace settings lock"))?;
        settings.set_workspace_tools_enabled(enabled)?;
        self.apply_workspace_tools_enabled(enabled);
        tracing::info!(enabled, "workspace tools preference saved");
        Ok(())
    }

    pub(super) fn workspace_path(&self, path: &Path) -> bool {
        let canonical = path.canonicalize().ok();
        self.registry
            .iter()
            .filter(|entry| entry.is_workspace_tool())
            .filter_map(RuntimeEntry::artifact)
            .any(|artifact| {
                self.lookup_roots.iter().any(|root| {
                    let managed = root.join(&artifact.dest_subdir);
                    path.starts_with(&managed)
                        || canonical.as_ref().is_some_and(|p| {
                            managed.canonicalize().is_ok_and(|dir| p.starts_with(dir))
                        })
                })
            })
    }

    fn managed_health(&self, entry: &RuntimeEntry, deep: bool) -> &'static str {
        let Some(artifact) = entry.artifact() else {
            return "unsupported";
        };
        let probe = artifact.probe.as_deref().unwrap_or(&entry.probe);
        for root in &self.lookup_roots {
            let dir = root.join(&artifact.dest_subdir);
            if !dir.exists() {
                continue;
            }
            let exe = dir.join(probe);
            if !exe.is_file() {
                return "damaged";
            }
            if deep {
                let verified = match verify_files(&dir, probe) {
                    Ok(value) => value,
                    Err(_) => return "damaged",
                };
                if probe_runtime_version(&exe).as_deref() != Some(&entry.version) {
                    return "damaged";
                }
                if !verified {
                    return "unverified";
                }
            } else if !entry.probe_is_compatible(&exe, &self.probes) {
                return "damaged";
            }
            return "installed";
        }
        "missing"
    }

    pub fn workspace_tools(&self, project: Option<&Path>, deep: bool) -> WorkspaceTools {
        let mut tools = Vec::new();
        let mut companions = BTreeMap::new();
        for req in requirements()
            .into_iter()
            .filter(|r| r.kind != RuntimeKind::Java)
        {
            let Some(entry) = self.find_entry(&self.selected_id(req.kind)) else {
                continue;
            };
            let managed = self.managed_health(&entry, deep);
            let found = self.resolve_runtime(&req, project, None).ok();
            let source = match &found {
                Some(r) if r.source == RuntimeSource::Managed => "managed",
                Some(r) if r.reason == "project runtime" => "project",
                Some(_) => "system",
                None => "missing",
            };
            let path_conflict = deep
                && executables_on_path(req.kind.command())
                    .first()
                    .is_some_and(|p| found.as_ref().is_none_or(|r| !same_path(&r.executable, p)));
            if deep {
                let names: &[&str] = if req.kind == RuntimeKind::Node {
                    &["npm", "npx"]
                } else {
                    &["pip"]
                };
                for name in names {
                    let version = found.as_ref().and_then(|r| {
                        let bin = r.executable.parent()?;
                        let filename = if cfg!(windows) {
                            if *name == "pip" {
                                "pip.exe".into()
                            } else {
                                format!("{name}.cmd")
                            }
                        } else {
                            name.to_string()
                        };
                        let candidates = [
                            bin.join(&filename),
                            bin.join("Scripts").join(&filename),
                            bin.join("pip3"),
                        ];
                        candidates
                            .iter()
                            .take(if *name == "pip" { 3 } else { 1 })
                            .find_map(|p| probe_runtime_version(p))
                    });
                    companions.insert(name.to_string(), version);
                }
            }
            let busy = self
                .downloads
                .lock()
                .map_or(true, |d| d.contains_key(&entry.id));
            tools.push(ToolStatus {
                available: entry.artifact().is_some_and(|a| a.sha256.is_some()),
                id: entry.id,
                name: entry.name,
                capability: entry.capability,
                target: entry.version,
                size_bytes: entry.size_bytes,
                requirement: req.version.unwrap_or_default(),
                version: found.map(|r| r.version),
                source,
                managed,
                path_conflict,
                busy,
            });
        }
        let free_bytes = fs2::available_space(&self.active_root).ok();
        let writable = deep.then(|| tempfile::tempfile_in(&self.active_root).is_ok());
        let report = WorkspaceTools {
            enabled: self.workspace_tools_enabled(),
            tools,
            free_bytes,
            writable,
            companions,
            dependents: None,
        };
        if deep {
            tracing::info!(report = ?report, "workspace tools diagnostics");
        }
        report
    }

    /// The UI confirms each id from a backend-generated plan. Re-evaluate
    /// immediately before the download, including platform and policy.
    pub async fn maintain_workspace_tool(
        &self,
        id: &str,
        reinstall: bool,
        progress: Arc<ProgressFn>,
    ) -> Result<()> {
        if !self.workspace_tools_enabled() {
            return Err(CoreError::invalid("workspace tool not enabled"));
        }
        let entry = self
            .find_entry(id)
            .filter(RuntimeEntry::is_workspace_tool)
            .ok_or_else(|| CoreError::invalid("unknown workspace tool"))?;
        if !entry.artifact().is_some_and(|a| a.sha256.is_some()) {
            return Err(CoreError::invalid(
                "no pinned workspace tool for this platform",
            ));
        }
        if !reinstall && self.managed_health(&entry, true) == "installed" {
            return Ok(());
        }
        if fs2::available_space(&self.active_root).is_ok_and(|n| n < entry.size_bytes) {
            return Err(CoreError::other("insufficient disk space"));
        }
        self.install(id, progress).await?;
        Ok(())
    }

    pub(super) fn activate_workspace_archive(
        &self,
        entry: &RuntimeEntry,
        artifact: &RuntimeArtifact,
        archive: &Path,
        staging: &Path,
        url: &str,
        hash: &str,
    ) -> Result<RuntimeStatusDto> {
        let stage = staging.join("payload");
        match artifact.archive {
            ArchiveKind::Zip => extract_zip_into(archive, &stage)?,
            ArchiveKind::TarGz => extract_tar_gz_into(archive, &stage)?,
            _ => return Err(CoreError::invalid("unsupported workspace archive")),
        }
        let probe = artifact.probe.as_deref().unwrap_or(&entry.probe);
        let executable = stage.join(probe);
        if !executable
            .canonicalize()
            .map_err(io_error)?
            .starts_with(stage.canonicalize().map_err(io_error)?)
            || probe_runtime_version(&executable).as_deref() != Some(&entry.version)
        {
            return Err(CoreError::invalid(
                "workspace tool failed staged version check",
            ));
        }
        let mut manifest = BTreeMap::new();
        files(&stage, &stage, &mut manifest)?;
        let executable_hash = manifest
            .iter()
            .find_map(|(name, digest)| (Path::new(name) == Path::new(probe)).then_some(digest))
            .ok_or_else(|| CoreError::invalid("workspace tool missing from staged payload"))?;
        std::fs::write(stage.join(MANIFEST), serde_json::to_vec(&manifest)?).map_err(io_error)?;
        let destination = self.active_root.join(&artifact.dest_subdir);
        crate::plugin_service::replace_managed_dir(
            &stage,
            &destination,
            &self.active_root,
            || {
                if !self.probes.accept_install(
                    &destination.join(probe),
                    executable_hash,
                    &entry.version,
                ) {
                    return Err(CoreError::invalid("workspace tool failed activation check"));
                }
                self.record_install(entry, artifact, url, Some(hash))
            },
        )?;
        tracing::info!(id = %entry.id, version = %entry.version, "workspace tool activated");
        Ok(self.describe(entry, Some((destination, "active")), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_acceptance_restores_the_previous_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let stage = tmp.path().join("stage");
        let active = tmp.path().join("sdk/node");
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&active).unwrap();
        std::fs::write(stage.join("tool"), "new").unwrap();
        std::fs::write(active.join("tool"), "old").unwrap();
        let result =
            crate::plugin_service::replace_managed_dir(&stage, &active, tmp.path(), || {
                assert_eq!(std::fs::read(active.join("tool")).unwrap(), b"new");
                Err(CoreError::Persistence("ledger unavailable".into()))
            });
        assert!(result.is_err());
        assert_eq!(std::fs::read(active.join("tool")).unwrap(), b"old");
        assert_eq!(std::fs::read(stage.join("tool")).unwrap(), b"new");
    }

    #[test]
    fn manifest_distinguishes_legacy_modified_and_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("python"), "binary").unwrap();
        std::fs::write(root.join("library"), "ok").unwrap();
        assert!(!verify_files(root, "python").unwrap());
        let mut manifest = BTreeMap::new();
        files(root, root, &mut manifest).unwrap();
        std::fs::write(root.join(MANIFEST), serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(verify_files(root, "python").unwrap());
        std::fs::write(root.join("library"), "bad").unwrap();
        assert!(verify_files(root, "python").is_err());
        std::fs::write(root.join("library"), "ok").unwrap();
        std::fs::remove_file(root.join("python")).unwrap();
        assert!(verify_files(root, "python").is_err());
    }

    #[test]
    fn every_managed_node_and_python_version_is_a_workspace_tool() {
        for entry in default_registry() {
            assert_eq!(
                entry.is_workspace_tool(),
                entry.id.starts_with("node-") || entry.id.starts_with("python-"),
                "{}",
                entry.id
            );
        }
        let mut plugin = super::super::tests::raw_entry(None);
        plugin.id = "node-fake".into();
        assert!(!plugin.is_workspace_tool());
    }

    #[tokio::test]
    async fn workspace_rejects_unrelated_or_disabled_downloads_and_bad_hashes() {
        let tmp = tempfile::tempdir().unwrap();
        let svc = RuntimeService::new(
            &[tmp.path().to_owned()],
            Arc::new(super::super::tests::BytesDownloader {
                bytes: b"corrupt".to_vec(),
            }),
        );
        let progress = super::super::tests::noop_progress();
        assert!(svc
            .maintain_workspace_tool("jdk-17", true, progress.clone())
            .await
            .is_err());
        svc.apply_workspace_tools_enabled(false);
        assert!(svc
            .maintain_workspace_tool("node-24", true, progress.clone())
            .await
            .is_err());
        svc.apply_workspace_tools_enabled(true);
        let previous = tmp.path().join("sdk/node-24");
        std::fs::create_dir_all(&previous).unwrap();
        std::fs::write(previous.join("tool"), "old").unwrap();
        let err = svc
            .maintain_workspace_tool("node-24", true, progress)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"));
        assert_eq!(std::fs::read(previous.join("tool")).unwrap(), b"old");
    }
}
