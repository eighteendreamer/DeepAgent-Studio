//! User-owned global and per-workspace MCP documents. A project is never
//! loaded from repository files and never shares process slots with another.
use super::*;
use deepagent_tools::ToolExecutionContext;
use sha2::{Digest, Sha256};
use std::path::Path;

// npx prepends its install and ancestor .bin directories to PATH. A long
// developer PATH can then disappear from the cmd.exe child entirely. Resolve
// only the launchers and system directories for our Windows catalog template.
#[cfg(windows)]
pub(super) fn npx_path(path: &str, windows: &Path) -> Option<String> {
    let mut bins = vec![windows.join("System32"), windows.to_owned()];
    let mut node = false;
    let mut npx = false;
    for dir in std::env::split_paths(path).filter(|p| p.is_absolute()) {
        let has_node = !node && dir.join("node.exe").is_file();
        let has_npx = !npx && (dir.join("npx.cmd").is_file() || dir.join("npx.exe").is_file());
        if has_node || has_npx {
            bins.push(dir);
            node |= has_node;
            npx |= has_npx;
        }
        if node && npx {
            break;
        }
    }
    std::env::join_paths(bins).ok()?.into_string().ok()
}

#[cfg(all(test, windows))]
#[test]
fn self_mcp_windows_path_keeps_selected_launchers_without_build_directories() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("node bin");
    let tools = root.path().join("tools");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    std::fs::write(bin.join("node.exe"), []).unwrap();
    std::fs::write(tools.join("npx.cmd"), []).unwrap();
    let mut paths = vec![root.path().join("build"); 250];
    paths.extend([bin.clone(), tools.clone()]);
    let long = std::env::join_paths(paths).unwrap();
    assert!(long.len() > 8191);
    let compact = npx_path(long.to_str().unwrap(), root.path()).unwrap();
    assert_eq!(
        std::env::split_paths(&compact).collect::<Vec<_>>(),
        [
            root.path().join("System32"),
            root.path().to_owned(),
            bin,
            tools
        ]
    );
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Revision {
    pub(super) body: Option<String>,
}

impl Revision {
    pub(super) fn state(&self) -> Result<McpState> {
        self.body
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map(|state| state.unwrap_or_default())
            .map_err(|_| CoreError::invalid("invalid saved MCP document"))
    }

    pub(crate) fn entry(&self, name: &str) -> Result<Option<McpServerDto>> {
        let state = self.state()?;
        Ok(state.config.servers.get(name).map(|cfg| {
            McpServerDto::from_config(name, cfg, state.enabled.get(name).copied().unwrap_or(true))
        }))
    }
}

impl McpService {
    pub(crate) const GLOBAL_BACKUP_KEY: &'static str = MCP_ID;

    pub(crate) fn backup_key(&self) -> &str {
        &self.document_id
    }

    pub(crate) fn backup_body(&self) -> Result<Option<String>> {
        self.check_management_access()?;
        let revision = self.revision()?;
        revision.state()?;
        Ok(revision.body)
    }

    pub(crate) fn validate_backup(body: Option<String>) -> Result<usize> {
        Ok(Revision { body }.state()?.config.servers.len())
    }

    pub(crate) fn restore_backup(
        self: &Arc<Self>,
        prior: Option<String>,
        saved: Option<String>,
        changes: &[deepagent_persistence::document_store::DocumentBodyChange<'_>],
        deletes: &[deepagent_persistence::document_store::DocumentBodyDelete<'_>],
    ) -> Result<usize> {
        self.check_management_access()?;
        let expected = Revision { body: prior };
        let before = expected.state()?;
        let mut target = Revision { body: saved }.state()?;
        let mut disabled = 0;
        // Restoring data grants no authority to launch a previously removed
        // command, connect to a different endpoint or re-enable a server.
        for (name, server) in &target.config.servers {
            if before.config.servers.get(name) != Some(server)
                || before.enabled.get(name) == Some(&false)
            {
                target.enabled.insert(name.clone(), false);
                disabled += 1;
            }
        }
        self.publish_state_with(&target, &expected, None, changes, deletes)?;
        Ok(disabled)
    }

    pub(crate) fn project_service(&self, root: &Path) -> Result<Arc<Self>> {
        let root = root
            .canonicalize()
            .map_err(|_| CoreError::invalid("MCP project unavailable"))?;
        let mut projects = self
            .project_services
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = projects.get(&root) {
            return Ok(existing.clone());
        }
        let id = format!(
            "project-v1-{:x}",
            Sha256::digest(root.as_os_str().as_encoded_bytes())
        );
        let mut project = Self {
            document_id: id,
            project_root: Some(root.clone()),
            runtime: self.runtime.clone(),
            db: self.db.clone(),
            projects: None,
            project_services: Default::default(),
            builtin_mcp_root: None,
            builtin_mcp_data: None,
            parallel_reads: Default::default(),
            preparation: Default::default(),
            status_feed: self.status_feed.clone(),
        };
        // Reserve names before the first run, even while startup is pending.
        let state = project.revision()?.state()?;
        project.preparation.reserve_project_names(&state);
        let service = Arc::new(project);
        // Only evict idle workspaces. An admitted run or pending approval owns
        // another Arc and keeps its unique publisher for the entire operation.
        const IDLE_LIMIT: usize = 8;
        if projects.len() >= IDLE_LIMIT {
            projects.retain(|_, entry| Arc::strong_count(entry) > 1);
        }
        projects.insert(root, service.clone());
        Ok(service)
    }

    pub(crate) fn revision(&self) -> Result<Revision> {
        let body = DocumentStore::new(&self.db)
            .get(MCP_COLLECTION, &self.document_id)?
            .map(|doc| doc.body);
        Ok(Revision { body })
    }

    pub(crate) fn check_management_access(&self) -> Result<()> {
        if let Some(root) = &self.project_root {
            if root.canonicalize().ok().as_ref() != Some(root)
                || !crate::TrustService::new(self.db.clone()).is_trusted(root)
            {
                return Err(CoreError::invalid("project trust required for MCP"));
            }
        }
        Ok(())
    }

    /// Stage a fresh, private client before taking the publication lock. A
    /// failure, cancellation or concurrent edit leaves the old client intact.
    pub(crate) async fn apply_verified(
        self: &Arc<Self>,
        expected: &Revision,
        name: &str,
        replacement: Option<&McpServerDto>,
        ctx: &ToolExecutionContext,
    ) -> Result<Option<usize>> {
        let mut state = expected.state()?;
        self.check_management_access()?;
        if ctx.is_cancelled()
            || &self
                .revision()
                .map_err(|_| CoreError::other("MCP read failed"))?
                != expected
        {
            return Err(CoreError::invalid("MCP plan cancelled or stale"));
        }
        let (staged, count) = if let Some(dto) = replacement {
            let cfg = dto
                .to_config()
                .map_err(|_| CoreError::invalid("invalid MCP template"))?;
            let (staged, count) = tokio::select! {
                biased;
                _ = ctx.cancelled() => return Err(CoreError::other("MCP edit cancelled")),
                result = self.stage_server(name, cfg.clone()) => result.map_err(|_| CoreError::other("MCP handshake or tool discovery failed"))?,
            };
            state.config.servers.insert(name.into(), cfg);
            state.enabled.insert(name.into(), true);
            (Some(staged), Some(count))
        } else {
            if state.config.servers.remove(name).is_none() {
                return Err(CoreError::invalid("MCP entry missing"));
            }
            state.enabled.remove(name);
            (None, None)
        };
        self.check_management_access()?;
        if ctx.is_cancelled() {
            return Err(CoreError::other("MCP edit cancelled"));
        }
        self.publish_state(&state, expected, staged)
            .map_err(|_| CoreError::other("MCP conflict or save failed"))?;
        // Resume any unrelated startups interrupted by the generation change.
        self.start_preparation();
        Ok(count)
    }
}
