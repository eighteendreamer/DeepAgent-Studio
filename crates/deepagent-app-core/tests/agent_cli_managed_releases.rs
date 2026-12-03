//! Opt-in official artifact acceptance. Never removes a user's CLI or data.
use async_trait::async_trait;
use deepagent_app_core::agent_cli::*;
use deepagent_app_core::runtime_service::{Downloader, ProgressFn, RuntimeService};
use deepagent_core::{CoreError, Result};
use deepagent_persistence::{agent_cli_store::AgentCliInstallation, Database};
use deepagent_tools::ToolExecutionContext;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;
#[derive(serde::Deserialize)]
struct Cached {
    url: String,
    path: PathBuf,
}
struct Cache {
    files: Vec<Cached>,
    corrupt_next: Arc<AtomicBool>,
}
#[async_trait]
impl Downloader for Cache {
    async fn download(
        &self,
        url: &str,
        dest: &Path,
        cancel: &CancellationToken,
        progress: &ProgressFn,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        let path = &self
            .files
            .iter()
            .find(|item| item.url == url)
            .ok_or_else(|| {
                CoreError::other(format!(
                    "official URL changed; refresh explicit acceptance cache: {url}"
                ))
            })?
            .path;
        let count = if url.ends_with(".tgz") && self.corrupt_next.swap(false, Ordering::SeqCst) {
            std::fs::write(dest, b"corrupt acceptance fixture")
                .map_err(|e| CoreError::other(e.to_string()))?;
            26
        } else {
            std::fs::copy(path, dest).map_err(|e| CoreError::other(e.to_string()))?
        };
        progress(count, Some(count));
        Ok(())
    }
}
struct NoScan;
#[async_trait]
impl AgentCliDiscovery for NoScan {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        panic!("individual management must not scan the system")
    }
}

#[tokio::test]
#[ignore = "explicit official download-cache JSON required; real version/initialize only, no prompts/login"]
async fn official_managed_clis_install_verify_and_uninstall_in_owned_directories() {
    let manifest =
        std::env::var_os("DEEPAGENT_CLI_DOWNLOAD_CACHE").expect("explicit cache manifest required");
    let downloads: Vec<Cached> = serde_json::from_slice(&std::fs::read(manifest).unwrap()).unwrap();
    let corrupt_next = Arc::new(AtomicBool::new(false));
    let downloader: Arc<dyn Downloader> = Arc::new(Cache {
        files: downloads,
        corrupt_next: corrupt_next.clone(),
    });
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let root = tempfile::tempdir_in(scratch).unwrap();
    let resources = root.path().join("files/runtimes");
    let runtime = Arc::new(deepagent_app_core::RuntimeBroker::new(Arc::new(
        RuntimeService::new(&[], Arc::new(deepagent_app_core::UnavailableDownloader)),
    )));
    let backend = Arc::new(
        LocalAgentCliManagementBackend::new(
            root.path().to_path_buf(),
            resources,
            runtime,
            downloader,
        )
        .unwrap(),
    );
    let service = Arc::new(
        AgentCliService::new(
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(NoScan),
        )
        .unwrap()
        .with_management(backend),
    );
    service.set_active(true);
    let ids = std::env::var("DEEPAGENT_CLI_ACCEPT_IDS").unwrap_or_else(|_| {
        "codex,claude-code,gemini,qwen-code,kimi-code,grok-build,mimo-code".into()
    });
    for id in ids.split(',') {
        let context = ToolExecutionContext::default().with_timeout(Duration::from_secs(180));
        let preview = service
            .prepare_management(
                AgentCliManagementRequest {
                    cli_id: id.into(),
                    operation: AgentCliManagementOperation::Install,
                    ..Default::default()
                },
                context.clone(),
            )
            .await
            .unwrap_or_else(|e| panic!("{id} preview: {e}"));
        let out = service
            .apply_management(&preview.id, context.clone())
            .await
            .unwrap_or_else(|e| panic!("{id} install: {e}"));
        assert_eq!(out.installed.len(), 1);
        let mut row = out.installed[0].clone();
        assert!(Path::new(&row.path).is_file());
        assert!(
            !service
                .snapshot()
                .unwrap()
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .unwrap()
                .enabled
        );
        let preview = service
            .prepare_management(
                AgentCliManagementRequest {
                    cli_id: id.into(),
                    operation: AgentCliManagementOperation::Update,
                    ..Default::default()
                },
                context.clone(),
            )
            .await
            .unwrap();
        assert!(
            !preview.blockers.is_empty(),
            "same release should not redownload"
        );
        if id == "codex" {
            use deepagent_app_core::install_ledger::LedgerStore;
            let ledger = LedgerStore::at(root.path(), root.path().join("install-ledger.json"));
            let mut previous = ledger
                .read()
                .unwrap()
                .entries
                .into_iter()
                .find(|entry| entry.id == "agent-cli:codex")
                .unwrap();
            // Only the owned fixture's recorded version is downgraded. This
            // exercises publication/recovery with integrity-checked upstream bytes.
            previous.version = Some("0.0.0-fixture".into());
            ledger.record(previous).unwrap();
            let update = || AgentCliManagementRequest {
                cli_id: id.into(),
                operation: AgentCliManagementOperation::Update,
                ..Default::default()
            };
            let plan = service
                .prepare_management(update(), context.clone())
                .await
                .unwrap();
            assert!(plan.blockers.is_empty());
            corrupt_next.store(true, Ordering::SeqCst);
            assert!(service
                .apply_management(&plan.id, context.clone())
                .await
                .is_err());
            assert!(
                Path::new(&row.path).is_file(),
                "bad update preserves the previous program"
            );
            let plan = service
                .prepare_management(update(), context.clone())
                .await
                .unwrap();
            let updated = service
                .apply_management(&plan.id, context.clone())
                .await
                .unwrap();
            assert!(updated.notes.is_empty());
            let next = updated.installed.into_iter().next().unwrap();
            assert_ne!(next.path, row.path);
            assert!(
                !Path::new(&row.path).exists(),
                "old owned version cleaned after DB publication"
            );
            row = next;
            eprintln!("codex: corrupt update preserved old program; retry published verified version and cleaned old files");
        }
        let preview = service
            .prepare_management(
                AgentCliManagementRequest {
                    cli_id: id.into(),
                    operation: AgentCliManagementOperation::Uninstall,
                    installation_id: Some(row.path.clone()),
                    ..Default::default()
                },
                context.clone(),
            )
            .await
            .unwrap();
        assert!(preview.blockers.is_empty(), "{id}: {:?}", preview.blockers);
        let removed = service
            .apply_management(&preview.id, context)
            .await
            .unwrap();
        assert!(removed.failed.is_empty(), "{id}: {:?}", removed.failed);
        assert!(!Path::new(&row.path).exists());
        eprintln!("{id}: version={}, protocol initialized; same-version update skipped; keep-data uninstall verified",row.version.as_deref().unwrap());
    }
}
