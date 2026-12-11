use super::*;
use std::fs;
use std::sync::{Arc, Mutex};

fn write_skill(root: &Path, id: &str, body: &str, disabled: bool) {
    let directory = root.join(id);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("SKILL.md"), format!(
        "---\nname: {id}\ndescription: Synthetic catalog fixture\ndisable-model-invocation: {disabled}\n---\n{body}"
    )).unwrap();
}

fn assert_matches_live(snapshot: &SkillCatalogSnapshot, service: &SkillsService) {
    let registry = service.manager().registry();
    let skills = registry
        .catalog()
        .into_iter()
        .map(|meta| registry.get(&meta.id).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        snapshot.hash,
        crate::run_capabilities::capability_hash(&skills).unwrap()
    );
    assert_eq!(snapshot.registry.len(), registry.len());
}

#[test]
fn catalog_snapshot_reuses_generation_until_explicit_reload() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    write_skill(&workspace, "fixture", "old body", false);
    let mut service =
        SkillsService::open(Some(workspace.clone()), root.path().join("installed")).unwrap();
    let first = service.catalog_snapshot().unwrap();
    assert_matches_live(&first, &service);
    let unchanged = service.catalog_snapshot().unwrap();
    assert!(
        Arc::ptr_eq(&first.registry, &unchanged.registry),
        "unchanged runs must share the immutable catalog"
    );
    assert_eq!(first.hash, unchanged.hash);

    write_skill(&workspace, "fixture", "new body", false);
    let before_reload = service.catalog_snapshot().unwrap();
    assert!(Arc::ptr_eq(&first.registry, &before_reload.registry));
    service.reload().unwrap();
    let reloaded = service.catalog_snapshot().unwrap();
    assert_matches_live(&reloaded, &service);
    assert!(!Arc::ptr_eq(&first.registry, &reloaded.registry));
    assert_ne!(
        first.hash, reloaded.hash,
        "body changes must advance identity even with identical tool schemas"
    );
    assert_eq!(
        first.registry.get("fixture").unwrap().body.trim(),
        "old body"
    );
    assert_eq!(
        reloaded.registry.get("fixture").unwrap().body.trim(),
        "new body"
    );

    write_skill(&workspace, "fixture", "new body", true);
    service.reload().unwrap();
    let disabled = service.catalog_snapshot().unwrap();
    assert_matches_live(&disabled, &service);
    assert_ne!(
        disabled.hash, reloaded.hash,
        "model invocation policy is part of catalog identity"
    );
    assert!(disabled.registry.body_for_invoke("fixture", None).is_err());
    assert!(reloaded.registry.body_for_invoke("fixture", None).is_ok());
}

#[test]
fn catalog_snapshot_updates_after_install_and_uninstall_and_retains_old_runs() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("download");
    write_skill(&source, "fixture", "installed body", false);
    let mut service = SkillsService::open(None, root.path().join("installed")).unwrap();
    let empty = service.catalog_snapshot().unwrap();
    service.install_from_temp(&source.join("fixture")).unwrap();
    let installed = service.catalog_snapshot().unwrap();
    assert_matches_live(&installed, &service);
    assert!(empty.registry.is_empty());
    assert_ne!(empty.hash, installed.hash);
    assert!(installed.registry.contains("fixture"));
    assert!(Arc::ptr_eq(
        &installed.registry,
        &service.catalog_snapshot().unwrap().registry
    ));
    assert!(service.uninstall("fixture").unwrap());
    let removed = service.catalog_snapshot().unwrap();
    assert_matches_live(&removed, &service);
    assert_eq!(empty.hash, removed.hash);
    assert!(removed.registry.is_empty());
    assert!(installed.registry.body_for_invoke("fixture", None).is_ok());
}

#[test]
fn catalog_snapshot_plugin_sync_only_invalidates_when_roots_change() {
    let root = tempfile::tempdir().unwrap();
    let plugin = root.path().join("plugin");
    write_skill(&plugin, "fixture", "plugin body", false);
    let mut service = SkillsService::open_v2(SkillsRoots {
        builtin: root.path().join("builtin"),
        marketplace: root.path().join("installed"),
        user: root.path().join("user"),
        workspace: None,
    })
    .unwrap();
    let empty = service.catalog_snapshot().unwrap();
    assert!(service.sync_plugin_roots(vec![plugin.clone()]).unwrap());
    let enabled = service.catalog_snapshot().unwrap();
    assert_matches_live(&enabled, &service);
    assert_ne!(empty.hash, enabled.hash);
    assert!(!service.sync_plugin_roots(vec![plugin]).unwrap());
    assert!(Arc::ptr_eq(
        &enabled.registry,
        &service.catalog_snapshot().unwrap().registry
    ));
    assert!(service.sync_plugin_roots(Vec::new()).unwrap());
    let disabled = service.catalog_snapshot().unwrap();
    assert_eq!(disabled.hash, empty.hash);
    assert!(disabled.registry.is_empty());
    assert!(enabled.registry.contains("fixture"));
}

#[test]
fn catalog_snapshot_failed_changes_keep_registry_and_hash_consistent() {
    let root = tempfile::tempdir().unwrap();
    let builtin = root.path().join("builtin");
    write_skill(&builtin, "fixture", "builtin body", false);
    let mut service = SkillsService::open_v2(SkillsRoots {
        builtin: builtin.clone(),
        marketplace: root.path().join("installed"),
        user: root.path().join("user"),
        workspace: None,
    })
    .unwrap();
    let first = service.catalog_snapshot().unwrap();
    assert!(service.uninstall("fixture").is_err());
    assert!(!service.uninstall("missing").unwrap());
    assert!(service
        .install_from_dir(root.path().join("missing"))
        .is_err());
    // Discovery fails before replacing the live manager: a root becomes a file.
    fs::rename(&builtin, root.path().join("retired-builtin")).unwrap();
    fs::write(&builtin, "not a directory").unwrap();
    assert!(service.reload().is_err());
    let after = service.catalog_snapshot().unwrap();
    assert_matches_live(&after, &service);
    assert!(Arc::ptr_eq(&first.registry, &after.registry));
    assert_eq!(first.hash, after.hash);
}

#[tokio::test]
async fn catalog_snapshot_registration_reuses_content_but_keeps_permission_checks() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    write_skill(&workspace, "fixture", "frozen tool body", false);
    let service = Arc::new(Mutex::new(
        SkillsService::open(Some(workspace.clone()), root.path().join("installed")).unwrap(),
    ));
    let mut first_tools = deepagent_tools::ToolRegistry::new();
    let first = crate::tool_runtime::register_skill_tool(&mut first_tools, Some(&service), None)
        .unwrap()
        .unwrap();
    let mut second_tools = deepagent_tools::ToolRegistry::new();
    let second = crate::tool_runtime::register_skill_tool(&mut second_tools, Some(&service), None)
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&first.registry, &second.registry));
    assert_eq!(first.hash, second.hash);
    write_skill(&workspace, "fixture", "replacement body", false);
    service.lock().unwrap().reload().unwrap();
    let mut next_tools = deepagent_tools::ToolRegistry::new();
    let next = crate::tool_runtime::register_skill_tool(&mut next_tools, Some(&service), None)
        .unwrap()
        .unwrap();
    assert_ne!(next.hash, first.hash);
    let args = serde_json::json!({"id":"fixture"});
    let allowed = deepagent_tools::PermissionSet::read_only();
    assert!(first_tools
        .invoke(
            "skill",
            args.clone(),
            &deepagent_tools::PermissionSet::empty(),
            false
        )
        .await
        .is_err());
    let frozen = first_tools
        .invoke("skill", args.clone(), &allowed, false)
        .await
        .unwrap();
    let current = next_tools
        .invoke("skill", args, &allowed, false)
        .await
        .unwrap();
    assert!(frozen.ok && current.ok);
    assert!(frozen.value["body"]
        .as_str()
        .unwrap()
        .contains("frozen tool body"));
    assert!(current.value["body"]
        .as_str()
        .unwrap()
        .contains("replacement body"));
}

#[test]
#[ignore = "explicit local catalog benchmark; no timing assertion"]
fn catalog_snapshot_latency_probe() {
    let root = tempfile::tempdir().unwrap();
    let mut manager = SkillManager::new(None, root.path().join("installed"));
    for index in 0..100 {
        let parsed = deepagent_skills::frontmatter::parse(&format!(
            "---\nname: Fixture {index}\ndescription: Synthetic benchmark fixture\n---\n{}",
            "body ".repeat(1024)
        ));
        manager.register(
            deepagent_skills::Skill::from_frontmatter(
                format!("fixture-{index:03}"),
                &parsed,
                SkillOrigin::BuiltIn,
            )
            .unwrap(),
        );
    }
    let mut service = SkillsService::from_manager(manager);
    let expected = service.catalog_snapshot().unwrap();
    let start = std::time::Instant::now();
    for _ in 0..100 {
        let snapshot = service.catalog_snapshot().unwrap();
        assert_eq!(snapshot.hash, expected.hash);
        std::hint::black_box(snapshot);
    }
    println!(
        "skill_snapshot_probe: skills=100 calls=100 elapsed_us={}",
        start.elapsed().as_micros()
    );
}
