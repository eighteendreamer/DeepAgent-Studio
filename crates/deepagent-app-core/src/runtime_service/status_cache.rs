//! Display-only resource snapshots. Never used for installation, execution or onboarding.
use super::*;
use serde::{Deserialize, Serialize};

const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub(super) struct StatusCache {
    path: Option<PathBuf>,
    // Serialize UI scans only. Live resolution and mutations never wait on a scan.
    snapshot: Mutex<Option<Snapshot>>,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    schema: u32,
    // Different versions can share a legacy ID. Index the actual artifact.
    rows: BTreeMap<String, RuntimeStatusDto>,
}

impl StatusCache {
    pub(super) fn at(root: &Path) -> Self {
        Self {
            path: Some(root.join("cache/runtime-status.json")),
            ..Self::default()
        }
    }

    fn load(&self) -> Option<Snapshot> {
        let file = std::fs::File::open(self.path.as_ref()?).ok()?;
        let snapshot: Snapshot = serde_json::from_reader(file.take(MAX_BYTES))
            .map_err(|error| tracing::warn!(%error, "discarding invalid resource snapshot"))
            .ok()?;
        (snapshot.schema == SCHEMA).then_some(snapshot)
    }

    fn save(&self, snapshot: &Snapshot) {
        let Some(path) = &self.path else { return };
        let result = serde_json::to_vec(snapshot)
            .map_err(CoreError::from)
            .and_then(|bytes| write_file_atomically(path, &bytes));
        if let Err(error) = result {
            tracing::warn!(%error, "resource snapshot unavailable on disk; retaining memory copy");
        }
    }
}

impl RuntimeService {
    // A managed install, uninstall or migration changes the affected probe.
    // No PATH search, process launch, ledger read or recursive size walk on hits.
    fn row_fingerprint(&self, entry: &RuntimeEntry, context: &Sha256) -> String {
        let mut digest = context.clone();
        let metadata = (
            &entry.id,
            &entry.version,
            &entry.name,
            &entry.capability,
            entry.size_bytes,
            &entry.probe,
            &entry.system_probe_paths,
            entry.artifact(),
        );
        digest.update(serde_json::to_vec(&metadata).expect("serializable catalog fields"));
        if let Some(artifact) = entry.artifact() {
            for root in &self.lookup_roots {
                let base = root.join(&artifact.dest_subdir);
                let probe = artifact.probe.as_deref().unwrap_or(&entry.probe);
                let mut stamp = |dir: &Path| {
                    let identity = std::fs::metadata(dir.join(probe))
                        .ok()
                        .map(|m| (m.is_file(), m.len(), m.modified().ok(), m.created().ok()));
                    digest
                        .update(serde_json::to_vec(&identity).expect("serializable file identity"));
                };
                stamp(&base);
                if artifact.archive == ArchiveKind::Installer {
                    if let Some(parent) = base.parent() {
                        stamp(parent);
                    }
                }
            }
        }
        hex_lower(&digest.finalize())
    }

    /// A cache-only miss lets the settings page show searchable metadata while
    /// the first scan runs. Forced refreshes also pick up external PATH changes.
    pub fn display_list(&self, force: bool, cache_only: bool) -> Option<Vec<RuntimeStatusDto>> {
        let mut slot = self
            .status_cache
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let snapshot = slot.get_or_insert_with(|| {
            self.status_cache.load().unwrap_or_else(|| Snapshot {
                schema: SCHEMA,
                rows: BTreeMap::new(),
            })
        });
        let mut context = Sha256::new();
        context.update(std::env::consts::OS);
        context.update(std::env::consts::ARCH);
        for root in &self.lookup_roots {
            context.update([0]);
            context.update(root.as_os_str().as_encoded_bytes());
        }
        context.update([0]);
        context.update(
            std::env::var_os("PATH")
                .unwrap_or_default()
                .as_encoded_bytes(),
        );
        let entries = self.catalog_entries();
        let mut changed = snapshot.rows.len() != entries.len();
        let mut statuses = Vec::with_capacity(entries.len());
        let mut keys = Vec::with_capacity(entries.len());
        for entry in &entries {
            let fingerprint = self.row_fingerprint(entry, &context);
            let cached = snapshot
                .rows
                .get(&fingerprint)
                .filter(|row| !force && row.id == entry.id && row.version == entry.version);
            let mut status = if let Some(row) = cached {
                row.clone()
            } else if cache_only {
                return None;
            } else {
                changed = true;
                self.status_of(entry)
            };
            // Preferences change independently of the installed files.
            status.is_default = RuntimeKind::from_capability(&entry.capability)
                .is_some_and(|kind| self.selected_id(kind) == entry.id);
            keys.push(fingerprint);
            statuses.push(status);
        }
        if changed && !cache_only {
            snapshot.rows = keys.into_iter().zip(statuses.iter().cloned()).collect();
            self.status_cache.save(snapshot);
        }
        Some(statuses)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{raw_entry, BytesDownloader};
    use super::*;

    fn service(state: &Path, registry: Vec<RuntimeEntry>) -> RuntimeService {
        RuntimeService::with_registry(
            &[state.join("runtimes")],
            Arc::new(BytesDownloader {
                bytes: b"model".to_vec(),
            }),
            registry,
        )
        .with_state_root(state)
    }

    #[test]
    fn complete_catalog_including_shared_legacy_ids_survives_restart() {
        let state = tempfile::tempdir().unwrap();
        let open = || service(state.path(), default_registry());
        let first = open().display_list(false, false).unwrap();
        let restarted = open();
        assert_eq!(restarted.display_list(false, true).unwrap(), first);
        restarted.set_default("node-22.22").unwrap();
        let rows = restarted.display_list(false, true).unwrap();
        assert!(rows
            .iter()
            .any(|row| row.id == "node-22.22" && row.is_default));
        assert!(!rows.iter().any(|row| row.id == "node-24" && row.is_default));
    }

    #[test]
    fn snapshot_restarts_without_probing_and_refresh_sees_external_changes() {
        let state = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let mut entry = raw_entry(None);
        entry
            .system_probe_paths
            .push(external.path().display().to_string());
        let open = || service(state.path(), vec![entry.clone()]);
        let first = open();
        assert!(first.display_list(false, true).is_none());
        assert!(!first.display_list(false, false).unwrap()[0].installed);
        std::fs::write(external.path().join(&entry.probe), b"external").unwrap();
        let restarted = open();
        restarted.set_plugin_resources(vec![]).unwrap();
        assert!(!restarted.display_list(false, true).unwrap()[0].installed);
        assert!(restarted.list()[0].installed);
        assert!(!restarted.catalog()[0].system_available);
        let fresh = restarted.display_list(true, false).unwrap();
        assert!(fresh[0].system_available);
        assert_eq!(fresh[0].actual_size_bytes, None);
        assert_eq!(open().display_list(false, true).unwrap(), fresh);
    }

    #[tokio::test]
    async fn snapshot_tracks_install_uninstall_and_registry_changes() {
        let state = tempfile::tempdir().unwrap();
        let open = || service(state.path(), vec![raw_entry(None)]);
        let svc = open();
        assert!(!svc.display_list(false, false).unwrap()[0].installed);
        svc.install("test-model", Arc::new(|_, _| {}))
            .await
            .unwrap();
        assert!(svc.display_list(false, true).is_none());
        assert_eq!(
            svc.display_list(false, false).unwrap()[0].actual_size_bytes,
            Some(5)
        );
        assert!(open().display_list(false, true).unwrap()[0].managed_installed);
        assert!(svc.uninstall("test-model").unwrap());
        assert!(!open().display_list(false, false).unwrap()[0].installed);
        let mut next = raw_entry(None);
        next.version = "v2".into();
        assert!(service(state.path(), vec![next])
            .display_list(false, true)
            .is_none());
        std::fs::write(state.path().join("cache/runtime-status.json"), b"broken").unwrap();
        assert!(open().display_list(false, true).is_none());
        assert!(!open().display_list(false, false).unwrap()[0].installed);
    }
}
