//! Passive metadata only. Normal runtime discovery may run an executable and
//! populate a probe cache, even when the caller only wants a listing.
use super::*;
use crate::plugin_storage::is_link;
use serde_json::{json, Value};
use std::fs;
use std::path::Component;

// Never follow a catalog entry across a symlink, junction or absolute prefix.
// Missing and inaccessible are different observations.
fn metadata_under(root: &Path, relative: &Path) -> std::io::Result<Option<fs::Metadata>> {
    let mut path = root.to_owned();
    let mut last = None;
    for component in std::iter::once(Component::CurDir).chain(relative.components()) {
        match component {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            _ => return Err(std::io::ErrorKind::InvalidInput.into()),
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) if is_link(&meta) => return Err(std::io::ErrorKind::PermissionDenied.into()),
            Ok(meta) => last = Some(meta),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Ok(last)
}

fn observe(
    root: &Path,
    entry: &RuntimeEntry,
    artifact: &RuntimeArtifact,
) -> std::io::Result<&'static str> {
    let dir = Path::new(&artifact.dest_subdir);
    let probe = Path::new(artifact.probe.as_deref().unwrap_or(&entry.probe));
    if !dir.components().all(|c| matches!(c, Component::Normal(_)))
        || dir.as_os_str().is_empty()
        || !probe
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        || probe.as_os_str().is_empty()
    {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let present = |base: &Path| -> std::io::Result<Option<&'static str>> {
        Ok(metadata_under(root, &base.join(probe))?.map(|meta| {
            if meta.is_file() && meta.len() > 0 {
                "file_present"
            } else if meta.is_dir()
                && RuntimeKind::from_capability(&entry.capability).is_none()
                && artifact.archive != ArchiveKind::Raw
            {
                "directory_present"
            } else {
                "incomplete"
            }
        }))
    };
    if let Some(state) = present(dir)? {
        return Ok(state);
    }
    if artifact.archive == ArchiveKind::Installer {
        if let Some(parent) = dir.parent() {
            if let Some(state) = present(parent)? {
                return Ok(state);
            }
        }
    }
    // Raw model files can share a directory. A sibling isn't a broken install.
    if artifact.archive != ArchiveKind::Raw && metadata_under(root, dir)?.is_some() {
        return Ok("incomplete");
    }
    Ok("missing")
}

impl RuntimeService {
    /// Returns the metadata-only managed-resource inventory for trusted host
    /// facades such as the desktop system-management page.
    ///
    /// This intentionally exposes the existing read-only inspection path
    /// without exposing runtime mutation APIs.
    pub fn inspect_managed_resources(&self) -> Result<Vec<Value>> {
        let downloading = self
            .downloads
            .lock()
            .map_err(|_| CoreError::other("runtime downloads unavailable"))?
            .keys()
            .cloned()
            .collect::<std::collections::HashSet<_>>();
        let mut entries = self.registry.clone();
        entries.extend(
            self.plugin_registry
                .read()
                .map_err(|_| CoreError::other("runtime catalog unavailable"))?
                .iter()
                .cloned(),
        );
        Ok(entries
            .iter()
            .map(|entry| {
                let mut state = "unsupported";
                let mut source = None;
                if let Some(artifact) = entry.artifact() {
                    state = "missing";
                    for (index, root) in self.lookup_roots.iter().enumerate() {
                        let observed = observe(root, entry, artifact).unwrap_or("unknown");
                        if observed == "missing" {
                            continue;
                        }
                        let found = matches!(observed, "file_present" | "directory_present");
                        if found || state == "missing" {
                            state = observed;
                            source = Some(if index == 0 { "active" } else { "fallback" });
                        }
                        if found {
                            break;
                        }
                    }
                }
                json!({"id":entry.id, "name":entry.name, "catalogVersion":entry.version,
                "capability":entry.capability, "estimatedDownloadBytes":entry.size_bytes,
                "workspaceTool":workspace_tools::is_workspace_id(&entry.id), "state":state,
                "source":source,"downloadActive":downloading.contains(&entry.id)})
            })
            .collect())
    }

    /// Returns metadata-only storage facts for the managed runtime root.
    pub fn inspect_managed_storage(&self) -> Value {
        inspect_storage(&self.active_root, Path::new("."))
    }
}

/// Only count regular files. Bound work even on a large or changing tree.
/// A partial count is a lower bound, never evidence of an empty directory.
pub(crate) fn inspect_storage(root: &Path, relative: &Path) -> Value {
    let mut remaining = 100_000usize;
    let mut bytes = 0u64;
    let mut complete = true;
    let mut pending = Vec::new();
    match metadata_under(root, relative) {
        Ok(Some(meta)) if meta.is_file() => bytes = meta.len(),
        Ok(Some(meta)) if meta.is_dir() => pending.push(root.join(relative)),
        Ok(None) => return json!({"state":"missing"}),
        _ => return json!({"state":"unknown"}),
    }
    'walk: while let Some(path) = pending.pop() {
        let Ok(items) = fs::read_dir(path) else {
            complete = false;
            continue;
        };
        for item in items {
            if remaining == 0 {
                complete = false;
                break 'walk;
            }
            remaining -= 1;
            let Ok(item) = item else {
                complete = false;
                continue;
            };
            let Ok(meta) = item.metadata() else {
                complete = false;
                continue;
            };
            if is_link(&meta) {
                complete = false;
                continue;
            }
            if meta.is_dir() {
                pending.push(item.path());
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    json!({"state":if complete { "measured" } else { "partial" }, "bytes":bytes})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_service::tests::raw_entry;

    #[test]
    fn passive_inventory_distinguishes_missing_incomplete_fallback_and_unsafe_paths() {
        let active = tempfile::tempdir().unwrap();
        let fallback = tempfile::tempdir().unwrap();
        let mut node = raw_entry(None);
        node.id = "node-24".into();
        node.capability = "node".into();
        node.probe = "node.cmd".into();
        let artifact = node.artifacts.get_mut(&Platform::current()).unwrap();
        artifact.dest_subdir = "sdk".into();
        artifact.archive = ArchiveKind::Zip;
        let mut invalid = node.clone();
        invalid.id = "invalid".into();
        invalid.probe = "../outside".into();
        let service = RuntimeService::with_registry_and_lookup(
            &[active.path().into()],
            &[fallback.path().into()],
            Arc::new(UnavailableDownloader),
            vec![node, raw_entry(None), invalid],
        );
        let read = || service.inspect_managed_resources().unwrap();
        assert_eq!(read()[0]["state"], "missing");
        fs::create_dir(active.path().join("sdk")).unwrap();
        fs::create_dir_all(active.path().join("speech/models")).unwrap();
        fs::write(active.path().join("speech/models/sibling.bin"), b"123").unwrap();
        assert_eq!(read()[0]["state"], "incomplete");
        assert_eq!(read()[1]["state"], "missing");
        assert_eq!(read()[2]["state"], "unknown");
        fs::create_dir(fallback.path().join("sdk")).unwrap();
        fs::write(
            fallback.path().join("sdk/node.cmd"),
            b"@echo called > %~dp0invoked.txt",
        )
        .unwrap();
        let items = read();
        assert_eq!(items[0]["source"], "fallback");
        assert_eq!(items[0]["state"], "file_present");
        assert_eq!(
            service.inspect_managed_storage(),
            json!({"bytes":3,"state":"measured"})
        );
        assert!(!fallback.path().join("sdk/invoked.txt").exists());
        assert!(!active.path().join(".probe-cache").exists());
        assert!(!json!(items).to_string().contains("example.com"));
    }

    #[test]
    fn storage_never_follows_parent_or_linked_categories() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(
            inspect_storage(root.path(), Path::new("../"))["state"],
            "unknown"
        );
        assert_eq!(
            inspect_storage(root.path(), Path::new("absent"))["state"],
            "missing"
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.path(), root.path().join("loop")).unwrap();
            assert_eq!(
                inspect_storage(root.path(), Path::new("loop/child"))["state"],
                "unknown"
            );
            assert_eq!(
                inspect_storage(root.path(), Path::new("."))["state"],
                "partial"
            );
        }
    }
}
