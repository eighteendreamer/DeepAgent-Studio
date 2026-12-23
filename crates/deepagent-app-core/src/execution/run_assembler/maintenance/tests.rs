use super::*;
use crate::{MemorySecretStore, SqliteSecretStore, TrustService, UnavailableDownloader};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::{document_store::DocumentStore, Database};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

fn host() -> Host {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let secrets = Arc::new(SqliteSecretStore::new(
        db.clone(),
        Arc::new(MemorySecretStore::new()),
    ));
    Host {
        settings: Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json("{}")),
            secrets,
        )),
        global: Arc::new(McpService::new(db.clone())),
        project: None,
        skills: None,
        plugins: None,
        runtime: None,
        updater: None,
        coordinator: Arc::new(RunCoordinator::new(db.clone())),
        db,
    }
}
fn all(host: Arc<Host>) -> HashMap<String, Arc<dyn Tool>> {
    registry(host)
        .map(|tool| (tool.descriptor().name, tool))
        .collect()
}
fn approve(tool: &Arc<dyn Tool>, args: &Value) -> ToolExecutionContext {
    let approval = tool.approval_constraint(args).unwrap().unwrap();
    assert!(!approval.prompt.unwrap().contains("PRIVATE_"));
    ToolExecutionContext::default().with_approval_binding(Some(approval.binding))
}
async fn approved(tool: &Arc<dyn Tool>, args: Value) -> ToolOutput {
    let ctx = approve(tool, &args);
    tool.invoke_with_context(args, ctx).await.unwrap()
}
fn seed(mcp: &McpService) {
    mcp.upsert(serde_json::from_value(json!({"name":"fixture","enabled":true,"transport":"stdio","command":"PRIVATE_CMD","env":{"TOKEN":"PRIVATE_ENV"}})).unwrap()).unwrap();
}
#[tokio::test]
async fn encrypted_roundtrip_preserves_access_and_undo_is_restorable() {
    let h = Arc::new(host());
    let tools = all(h.clone());
    assert_eq!(tools.len(), 8);
    seed(&h.global);
    h.settings.set_welcome_name("PRIVATE_OLD").unwrap();
    let exported = tools[CONFIG_EXPORT].invoke(json!({})).await.unwrap();
    assert!(exported.ok);
    assert!(exported.value["sensitiveFieldsExcluded"].as_bool() == Some(true));
    assert!(!exported.value.to_string().contains("PRIVATE_"));
    let changed = approved(&tools[CONFIG_SET], json!({"config":{"language":"english"}})).await;
    assert!(changed.ok && changed.value["verified"].as_bool() == Some(true));
    assert_eq!(h.settings.load().unwrap().unwrap().language, "english");
    let imported = approved(
        &tools[CONFIG_IMPORT],
        json!({"config":exported.value["config"].clone()}),
    )
    .await;
    assert!(imported.ok && imported.value["verified"].as_bool() == Some(true));
    assert_eq!(h.settings.load().unwrap().unwrap().language, "");
    let created = approved(&tools[CREATE], json!({})).await;
    assert!(created.ok);
    let args = json!({"backup_id":created.value["backup"]["backup_id"]});
    let entries = tools[LIST].invoke(json!({})).await.unwrap();
    // `self_config_set` and `self_config_import` each preserve the previous
    // state before applying a mutation. The explicit create below is the
    // third point, so all three entries are expected and independently usable.
    assert_eq!(entries.value["total"], 3);
    let checked = tools[VALIDATE].invoke(args.clone()).await.unwrap();
    assert_eq!(checked.value["mcpCount"], 1);
    for v in [created.value, entries.value, checked.value] {
        assert!(!v.to_string().contains("PRIVATE_"))
    }
    let index = DocumentStore::new(&h.db)
        .list("recovery_points_v1")
        .unwrap();
    assert!(!index[0].body.contains("PRIVATE_"));
    h.global.remove("fixture").unwrap();
    h.settings.set_welcome_name("new").unwrap();
    h.settings
        .set_active_permission_preset(crate::PermissionPreset::FullAccess)
        .unwrap();
    let before = h.settings.load().unwrap().unwrap();
    let restored = approved(&tools[RESTORE], args).await;
    assert_eq!(restored.value["mcpHeldDisabled"], 1);
    assert_eq!(h.settings.welcome_name().unwrap(), "PRIVATE_OLD");
    assert_eq!(
        h.settings.load().unwrap().unwrap().approval_policy,
        before.approval_policy
    );
    let saved = h.global.get("fixture").unwrap().unwrap();
    assert!(!saved.enabled);
    assert_eq!(saved.env["TOKEN"], "PRIVATE_ENV");
    assert!(
        approved(
            &tools[RESTORE],
            json!({"backup_id":restored.value["rollback_id"]})
        )
        .await
        .ok
    );
    assert_eq!(h.settings.welcome_name().unwrap(), "new");
    assert!(h.global.list().unwrap().is_empty());
}

#[test]
fn desktop_recovery_facade_uses_the_same_encrypted_roundtrip() {
    let h = host();
    seed(&h.global);
    h.settings.set_welcome_name("desktop-before").unwrap();

    let created = h
        .settings
        .desktop_create_recovery_point(&h.global, json!({"source":"desktop-test"}))
        .unwrap();
    let backup_id = created["backup"]["backup_id"].as_str().unwrap();
    assert_eq!(
        h.settings.desktop_recovery_points(&h.global).unwrap()["total"],
        1
    );
    assert_eq!(
        h.settings
            .desktop_validate_recovery_point(&h.global, backup_id)
            .unwrap()["state"],
        "valid"
    );

    h.settings.set_welcome_name("desktop-after").unwrap();
    let restored = h
        .settings
        .desktop_restore_recovery_point(&h.global, backup_id, json!({}))
        .unwrap();
    assert_eq!(restored["state"], "restored");
    assert_eq!(h.settings.welcome_name().unwrap(), "desktop-before");
}

#[tokio::test]
async fn self_config_set_synchronizes_workspace_runtime_state() {
    let mut fixture = host();
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(RuntimeService::new(
        &[root.path().to_owned()],
        Arc::new(UnavailableDownloader),
    ));
    runtime.apply_workspace_tools_enabled(true);
    fixture.runtime = Some(runtime.clone());
    let h = Arc::new(fixture);
    let tools = all(h.clone());

    let changed = approved(
        &tools[CONFIG_SET],
        json!({"config":{"workspace_tools_enabled":false}}),
    )
    .await;

    assert!(changed.ok);
    assert_eq!(h.settings.workspace_tools_enabled().unwrap(), false);
    assert!(!runtime.workspace_tools_enabled());
}

#[tokio::test]
async fn restore_is_atomic_on_failure_and_rejects_stale_or_corrupt_inputs() {
    let h = Arc::new(host());
    let tools = all(h.clone());
    h.settings.set_welcome_name("old").unwrap();
    let created = approved(&tools[CREATE], json!({})).await;
    let args = json!({"backup_id":created.value["backup"]["backup_id"]});
    let restore = &tools[RESTORE];
    let stale = approve(restore, &args);
    h.settings.set_welcome_name("concurrent").unwrap();
    assert!(
        !restore
            .invoke_with_context(args.clone(), stale)
            .await
            .unwrap()
            .ok
    );
    seed(&h.global);
    h.db.with_conn(|conn| { conn.execute_batch("CREATE TRIGGER fail_restore BEFORE UPDATE ON documents WHEN OLD.collection='mcp' BEGIN SELECT RAISE(ABORT,'PRIVATE_FAILURE'); END;").unwrap();Ok(()) }).unwrap();
    let failed = approved(restore, args.clone()).await;
    assert!(!failed.ok && !failed.value.to_string().contains("PRIVATE_"));
    assert_eq!(h.settings.welcome_name().unwrap(), "concurrent");
    assert!(h.global.get("fixture").unwrap().unwrap().enabled);
    assert_eq!(
        tools[LIST].invoke(json!({})).await.unwrap().value["total"],
        1
    );
    h.db.with_conn(|conn| {
        conn.execute(
            "UPDATE secret_records SET ciphertext=x'00' WHERE name LIKE 'recovery_point_v1:%'",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    assert!(!tools[VALIDATE].invoke(args.clone()).await.unwrap().ok);
    assert!(restore.approval_constraint(&args).is_err());
}
#[tokio::test]
async fn project_points_are_scoped_and_trust_is_rechecked() {
    let mut h = host();
    let dir = tempfile::tempdir().unwrap();
    let trust = TrustService::new(h.db.clone());
    trust.set_trusted(dir.path()).unwrap();
    h.project = Some(h.global.project_service(dir.path()).unwrap());
    let h = Arc::new(h);
    let tools = all(h.clone());
    let created = approved(&tools[CREATE], json!({"scope":"project"})).await;
    assert_eq!(created.value["backup"]["scope"], "project");
    let id = &created.value["backup"]["backup_id"];
    assert_eq!(
        tools[LIST].invoke(json!({})).await.unwrap().value["total"],
        0
    );
    assert!(tools[RESTORE]
        .approval_constraint(&json!({"backup_id":id}))
        .is_err());
    let args = json!({"scope":"project","backup_id":id});
    seed(&h.global);
    seed(h.project.as_ref().unwrap());
    h.settings.set_welcome_name("unchanged").unwrap();
    let restored = approved(&tools[RESTORE], args.clone()).await;
    assert!(restored.ok);
    assert!(h.project.as_ref().unwrap().list().unwrap().is_empty());
    assert!(h.global.get("fixture").unwrap().unwrap().enabled);
    assert_eq!(h.settings.welcome_name().unwrap(), "unchanged");
    let ctx = approve(&tools[RESTORE], &args);
    trust.set_untrusted(dir.path()).unwrap();
    assert!(
        !tools[RESTORE]
            .invoke_with_context(args, ctx)
            .await
            .unwrap()
            .ok
    );
}
#[derive(Default)]
struct MockUpdater {
    release: Mutex<Option<UpdateInfo>>,
    fail: AtomicBool,
    installed: AtomicBool,
}
#[async_trait::async_trait]
impl DesktopUpdater for MockUpdater {
    fn current_version(&self) -> String {
        "1.0.0".into()
    }
    fn staged(&self) -> Option<UpdateInfo> {
        self.release.lock().unwrap().clone()
    }
    async fn check(&self) -> Result<Option<UpdateInfo>> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(CoreError::other("PRIVATE_NETWORK"));
        }
        Ok(self.staged())
    }
    async fn download(&self, id: Uuid) -> Result<usize> {
        let mut stage = self.release.lock().unwrap();
        let v = stage.as_mut().filter(|v| v.id == id).ok_or_else(invalid)?;
        if self.fail.load(Ordering::SeqCst) {
            return Err(CoreError::other("bad signature"));
        }
        v.downloaded = true;
        Ok(4096)
    }
    fn install(&self, id: Uuid) -> Result<()> {
        if !self.staged().is_some_and(|v| v.id == id && v.downloaded) {
            return Err(invalid());
        }
        self.installed.store(true, Ordering::SeqCst);
        Ok(())
    }
}
#[tokio::test]
async fn update_failure_is_not_current_and_install_needs_a_fresh_single_approval() {
    let mut h = host();
    let updater = Arc::new(MockUpdater::default());
    h.updater = Some(updater.clone());
    let h = Arc::new(h);
    let tools = all(h.clone());
    assert_eq!(tools.len(), 11);
    assert_eq!(
        approved(&tools[CHECK], json!({})).await.value["state"],
        "up_to_date"
    );
    updater.fail.store(true, Ordering::SeqCst);
    let failure = approved(&tools[CHECK], json!({})).await;
    assert!(!failure.ok && !failure.value.to_string().contains("PRIVATE_"));
    let id = Uuid::new_v4();
    *updater.release.lock().unwrap() = Some(UpdateInfo {
        id,
        version: "2.0.0".into(),
        downloaded: false,
    });
    let args = json!({"update_id":id.to_string()});
    assert!(!approved(&tools[DOWNLOAD], args.clone()).await.ok);
    assert!(tools[INSTALL].approval_constraint(&args).is_err());
    assert!(tools[DOWNLOAD]
        .approval_constraint(&json!({"update_id":id.to_string(),"url":"https://example.invalid"}))
        .is_err());
    updater.fail.store(false, Ordering::SeqCst);
    let ctx = approve(&tools[DOWNLOAD], &args);
    assert!(
        tools[DOWNLOAD]
            .invoke_with_context(args.clone(), ctx.clone())
            .await
            .unwrap()
            .ok
    );
    assert!(!updater.installed.load(Ordering::SeqCst));
    let next = all(h);
    let install = &next[INSTALL];
    let fresh = approve(install, &args);
    assert!(
        !install
            .invoke_with_context(args.clone(), ctx)
            .await
            .unwrap()
            .ok
    );
    assert!(
        install
            .invoke_with_context(args.clone(), fresh.clone())
            .await
            .unwrap()
            .ok
    );
    assert!(updater.installed.load(Ordering::SeqCst));
    assert!(!install.invoke_with_context(args, fresh).await.unwrap().ok);
}
