//! Cross-shell contract checks use disposable SQLite and MemorySecretStore only.
use super::*;
use deepagent_ssh::*;

#[::core::prelude::v1::test]
fn hooks_append_remove_and_reject_stale_or_invalid_drafts_without_execution() {
    let s = Services::open().unwrap();
    let initial = hooks::load(&s).unwrap();
    let first = r#"{"hooks":{"PreToolUse":[{"matcher":"Read","if":"Read(*)","once":true,"hooks":[{"type":"command","command":"fixture-not-executed"}]}]}}"#;
    let saved = hooks::append(&s, initial.json.clone(), first.into()).unwrap();
    assert_eq!(saved.groups.len(), 1);
    assert!(
        serde_json::from_str::<serde_json::Value>(&saved.json).unwrap()["hooks"]["PreToolUse"][0]
            ["once"]
            .as_bool()
            .unwrap()
    );
    assert!(hooks::append(&s, initial.json, first.into()).is_err());
    assert!(hooks::append(&s, saved.json.clone(), "invalid".into()).is_err());
    assert_eq!(s.settings.hooks_json().unwrap(), saved.json);
    let second = hooks::append(&s, saved.json.clone(), first.into()).unwrap();
    assert_eq!(second.groups.len(), 2);
    let remaining = hooks::remove(&s, second.json, "PreToolUse".into(), 0).unwrap();
    assert_eq!(remaining.groups.len(), 1);
    assert!(hooks::remove(&s, saved.json, "PreToolUse".into(), 20).is_err());
    assert_eq!(hooks::load(&s).unwrap().groups.len(), 1);
}

#[::core::prelude::v1::test]
fn mcp_disabled_crud_preserves_hidden_fields_and_rejects_plugin_mutation() {
    let s = Services::open().unwrap();
    let mut dto = mcp::empty();
    dto.name = "fixture".into();
    dto.enabled = false;
    dto.command = Some("fixture-never-launched".into());
    dto.cwd = Some(s.db.data_root().to_string_lossy().into_owned());
    dto.headers.insert("X-Fixture".into(), "fixture".into());
    dto.response_limit_bytes = Some(4096);
    mcp::save(&s, dto.clone()).unwrap();
    let listed = mcp::list(&s).unwrap();
    let v = listed.iter().find(|v| v.name == "fixture").unwrap();
    assert_eq!(v.cwd, dto.cwd);
    assert_eq!(v.headers, dto.headers);
    assert_eq!(v.response_limit_bytes, dto.response_limit_bytes);
    let mut invalid = dto.clone();
    invalid.transport = "not-a-transport".into();
    assert!(mcp::save(&s, invalid).is_err());
    assert_eq!(
        mcp::list(&s)
            .unwrap()
            .iter()
            .find(|v| v.name == "fixture")
            .unwrap()
            .transport,
        "stdio"
    );
    // A real plugin manifest contributes a read-only disabled overlay.
    let plugin = deepagent_app_core::data_root::UserPaths::under(s.db.data_root())
        .plugins
        .join("fixture/.claude-plugin");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(
        plugin.join("plugin.json"),
        r#"{"name":"fixture","version":"1.0.0","mcpServers":".mcp.json"}"#,
    )
    .unwrap();
    std::fs::write(
        plugin.parent().unwrap().join(".mcp.json"),
        r#"{"mcpServers":{"overlay":{"command":"fixture-never-launched","disabled":true}}}"#,
    )
    .unwrap();
    let overlay = mcp::list(&s)
        .unwrap()
        .into_iter()
        .find(|v| v.read_only)
        .expect("plugin contributes read-only overlay");
    assert!(
        s.ext
            .plugins()
            .unwrap()
            .ready_snapshot()
            .0
            .mcp_config
            .servers
            .is_empty(),
        "settings metadata must not publish executable tools"
    );
    assert!(mcp::remove(&s, &overlay.name).is_err());
    assert!(mcp::enable(&s, &overlay.name, false).is_err());
    assert!(mcp::save(&s, overlay).is_err());
    mcp::remove(&s, "fixture").unwrap();
    assert!(!mcp::list(&s).unwrap().iter().any(|v| v.name == "fixture"));
}

fn ssh_request() -> CreateSshConnectionRequest {
    CreateSshConnectionRequest {
        name: "离线连接样例".into(),
        host: "fixture.invalid".into(),
        port: 22,
        username: "fixture".into(),
        auth_type: SshAuthType::Chain,
        agent_fingerprint: None,
        authentication_factors: Some(vec![SshAuthenticationFactorRequest {
            id: None,
            auth_type: SshAuthType::Password,
            key_path: None,
            key_content: None,
            certificate_path: None,
            password: Some("fixture-secret".into()),
            passphrase: None,
        }]),
        proxy: None,
        jump: None,
        timing: Default::default(),
        advanced: Default::default(),
        key_path: None,
        key_content: None,
        certificate_path: None,
        known_hosts_path: None,
        host_key_policy: SshHostKeyPolicy::Strict,
        password: None,
    }
}
#[::core::prelude::v1::test]
fn ssh_crud_uses_encrypted_adapter_and_opaque_factor_ids_without_network() {
    let s = Services::open().unwrap();
    let created = connections::save(&s, None, ssh_request()).unwrap();
    assert!(created.authentication_factors[0].has_password);
    assert!(!serde_json::to_string(&created)
        .unwrap()
        .contains("fixture-secret"));
    let mut edit = ssh_request();
    edit.name = "更新连接样例".into();
    let factor = &created.authentication_factors[0];
    edit.authentication_factors = Some(vec![SshAuthenticationFactorRequest {
        id: Some(factor.id.clone()),
        auth_type: factor.auth_type,
        key_path: None,
        key_content: None,
        certificate_path: None,
        password: None,
        passphrase: None,
    }]);
    let saved = connections::save(&s, Some(created.id.clone()), edit).unwrap();
    assert_eq!(saved.name, "更新连接样例");
    assert!(saved.authentication_factors[0].has_password);
    let mut invalid = ssh_request();
    invalid.port = 0;
    assert!(connections::save(&s, None, invalid).is_err());
    assert_eq!(connections::list(&s).unwrap().len(), 1);
    s.async_runtime
        .block_on(s.ext.ssh().remove_connection(&created.id))
        .unwrap();
    assert!(connections::list(&s).unwrap().is_empty());
    assert!(!s.db.data_root().join("ssh/connections.json").exists());
}

#[::core::prelude::v1::test]
fn runtime_migration_uses_shared_non_destructive_copy() {
    let s = Services::open().unwrap();
    let root = s.db.data_root();
    let source = root.join("old-runtimes");
    let destination = root.join("new-runtimes");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&destination).unwrap();
    std::fs::write(source.join("keep"), "old").unwrap();
    std::fs::write(source.join("missing"), "resource").unwrap();
    std::fs::write(destination.join("keep"), "new").unwrap();
    deepagent_app_core::runtime_service::copy_legacy_runtime_dir(&source, &destination).unwrap();
    assert_eq!(
        std::fs::read_to_string(destination.join("keep")).unwrap(),
        "new"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("missing")).unwrap(),
        "resource"
    );
    assert!(source.join("missing").is_file());
    assert!(
        deepagent_app_core::runtime_service::copy_legacy_runtime_dir(
            &source,
            &source.join("nested")
        )
        .is_err()
    );
    let (items, roots) = resources::list(&s).unwrap();
    assert!(!items.is_empty());
    assert!(roots
        .active_root
        .starts_with(&root.to_string_lossy().to_string()));
}

#[::core::prelude::v1::test]
fn shared_ssh_adapter_migrates_legacy_only_after_secret_write_and_reloads_same_key() {
    use deepagent_app_core::secret_store::ssh::SqliteSshConfigStore;
    let s = Services::open().unwrap();
    let legacy = s.db.data_root().join("legacy-connections.json");
    let config = SshConnectionConfig::new(
        "fixture",
        "fixture.invalid",
        22,
        "fixture",
        SshAuthType::Agent,
    );
    let document = serde_json::to_string(&std::collections::HashMap::from([(
        config.id.clone(),
        config,
    )]))
    .unwrap();
    std::fs::write(&legacy, &document).unwrap();
    struct Unavailable;
    impl SecretStore for Unavailable {
        fn get(&self, _: &str) -> deepagent_core::error::Result<Option<String>> {
            Ok(None)
        }
        fn set(&self, _: &str, _: &str) -> deepagent_core::error::Result<()> {
            Err(deepagent_core::error::CoreError::other(
                "fixture write unavailable",
            ))
        }
        fn delete(&self, _: &str) -> deepagent_core::error::Result<()> {
            Ok(())
        }
    }
    let unavailable = SqliteSshConfigStore {
        secrets: Arc::new(Unavailable),
        legacy_path: legacy.clone(),
    };
    assert!(s.async_runtime.block_on(unavailable.load()).is_err());
    assert_eq!(std::fs::read_to_string(&legacy).unwrap(), document);
    let secrets = Arc::new(MemorySecretStore::new());
    let adapter = SqliteSshConfigStore {
        secrets: secrets.clone(),
        legacy_path: legacy.clone(),
    };
    let loaded = s.async_runtime.block_on(adapter.load()).unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(!legacy.exists());
    let reopened = SqliteSshConfigStore {
        secrets,
        legacy_path: legacy,
    };
    assert_eq!(
        s.async_runtime.block_on(reopened.load()).unwrap()[0].id,
        loaded[0].id
    );
}
