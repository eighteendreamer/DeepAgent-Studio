use super::*;
pub(super) fn fixture() -> (
    tempfile::TempDir,
    LocalAgentCliManagementBackend,
    LedgerEntry,
) {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let dir = tempfile::tempdir_in(scratch).unwrap();
    let root = dir.path().join("data");
    let resources = root.join("files/runtimes");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let broker = Arc::new(crate::RuntimeBroker::new(Arc::new(RuntimeService::new(
        &[],
        Arc::new(crate::UnavailableDownloader),
    ))));
    let mut host = LocalAgentCliManagementBackend::new(
        root.clone(),
        resources,
        broker,
        Arc::new(crate::UnavailableDownloader),
    )
    .unwrap();
    host.home = home;
    let version = host.base("gemini").join("version-fixture");
    std::fs::create_dir_all(&version).unwrap();
    let binary = version.join("cli.js");
    std::fs::write(&binary, b"fixture").unwrap();
    let entry = LedgerEntry {
        id: ledger_id("gemini"),
        kind: InstallKind::Runtime,
        version: Some("1.0.0".into()),
        source: InstallSource {
            kind: InstallSourceKind::Registry,
            spec: "fixture".into(),
        },
        path: binary
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        sidecars: vec![version
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned()],
        sha256: None,
        installed_at: "1".into(),
        last_updated: None,
    };
    let entry = host.ledger().record(entry).unwrap();
    (dir, host, entry)
}
#[tokio::test]
async fn managed_removal_preserves_data_by_default_and_shared_data_requires_selection() {
    for full in [false, true] {
        let (_dir, host, entry) = fixture();
        let data = host.home.join(".gemini");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.json"), "fixture only").unwrap();
        let request = AgentCliManagementRequest {
            cli_id: "gemini".into(),
            operation: AgentCliManagementOperation::Uninstall,
            remove_scope: if full {
                AgentCliRemoveScope::Full
            } else {
                AgentCliRemoveScope::KeepData
            },
            include_shared_data: full,
            ..Default::default()
        };
        let prepared = host
            .prepare_removal(request, vec![], Some(entry.clone()))
            .unwrap();
        assert!(prepared.preview().blockers.is_empty());
        let out = prepared
            .apply(ToolExecutionContext::default())
            .await
            .unwrap();
        assert!(out.failed.is_empty());
        assert!(!entry.absolute_path(&host.root).unwrap().exists());
        assert_eq!(data.exists(), !full);
        assert!(host.entry("gemini").unwrap().is_none());
    }
}
#[tokio::test]
async fn stale_preview_and_unknown_external_instance_cannot_delete_files() {
    let (_dir, host, entry) = fixture();
    let program = entry.absolute_path(&host.root).unwrap();
    let request = AgentCliManagementRequest {
        cli_id: "gemini".into(),
        operation: AgentCliManagementOperation::Uninstall,
        ..Default::default()
    };
    let prepared = host
        .prepare_removal(request.clone(), vec![], Some(entry.clone()))
        .unwrap();
    let mut changed = entry.clone();
    changed.version = Some("2.0.0".into());
    host.ledger().record(changed).unwrap();
    assert!(prepared
        .apply(ToolExecutionContext::default())
        .await
        .is_err());
    assert!(program.exists());
    let mut external = request;
    external.installation_id = Some(host.home.join("unowned.exe").to_string_lossy().into_owned());
    let plan = host.prepare_removal(external, vec![], Some(entry)).unwrap();
    assert!(!plan.preview().blockers.is_empty());
    assert!(checked(&host.root, &host.root).is_err());
    assert!(checked(&host.root.join("../outside"), &host.root).is_err());
}

#[cfg(windows)]
#[tokio::test]
async fn partial_removal_keeps_the_ledger_so_locked_user_data_can_be_retried() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, host, entry) = fixture();
    let data = host.home.join(".gemini");
    std::fs::create_dir_all(&data).unwrap();
    let file = data.join("fixture.json");
    std::fs::write(&file, "fixture").unwrap();
    let locked = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    let request = AgentCliManagementRequest {
        cli_id: "gemini".into(),
        operation: AgentCliManagementOperation::Uninstall,
        remove_scope: AgentCliRemoveScope::Full,
        include_shared_data: true,
        ..Default::default()
    };
    let prepared = host
        .prepare_removal(request.clone(), vec![], Some(entry.clone()))
        .unwrap();
    let outcome = prepared
        .apply(ToolExecutionContext::default())
        .await
        .unwrap();
    assert!(!outcome.failed.is_empty());
    assert!(outcome.removed_paths.is_empty());
    assert!(host.entry("gemini").unwrap().is_some());
    drop(locked);
    let prepared = host
        .prepare_removal(request, vec![], host.entry("gemini").unwrap())
        .unwrap();
    let outcome = prepared
        .apply(ToolExecutionContext::default())
        .await
        .unwrap();
    assert!(outcome.failed.is_empty());
    assert!(!data.exists());
    assert!(host.entry("gemini").unwrap().is_none());
}
