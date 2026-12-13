//! 真实内置插件回归：固定当前插件包的组件计数与加载边界。
//!
//! 这些 fixture 来自桌面应用实际随包资源，不使用人工构造的理想目录。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use deepagent_app_core::plugin_loader::{load_plugins, PluginLoadError, PluginRoots};
use deepagent_app_core::{PluginExecutionKind, PluginHealthStatus, PluginService};

struct NoDownload;

#[async_trait::async_trait]
impl deepagent_app_core::runtime_service::Downloader for NoDownload {
    async fn download(
        &self,
        _url: &str,
        _dest: &Path,
        _cancel: &tokio_util::sync::CancellationToken,
        _progress: &deepagent_app_core::runtime_service::ProgressFn,
    ) -> deepagent_core::Result<()> {
        Err(deepagent_core::CoreError::other(
            "download is not part of this fixture",
        ))
    }
}

const EXPECTED: &[(&str, u32, u32, u32, u32, u32, u32)] = &[
    // name, skills, mcp, hooks, commands, apps, output styles
    ("browser", 0, 0, 0, 1, 1, 0),
    ("computer-control", 1, 0, 0, 0, 0, 0),
    ("files", 0, 0, 0, 1, 1, 0),
    ("meeting-recorder", 0, 0, 0, 1, 1, 0),
    ("office-agent", 0, 0, 0, 1, 1, 1),
    ("project-map", 0, 0, 0, 1, 1, 0),
    ("rea", 1, 1, 0, 0, 0, 0),
    ("side-chat", 0, 0, 0, 1, 1, 0),
    ("subagent-manager", 0, 0, 0, 0, 0, 0),
    ("terminal", 0, 0, 0, 1, 1, 0),
    ("utilities", 0, 0, 0, 0, 1, 0),
    ("wedecode", 0, 0, 0, 1, 0, 0),
];

const EXISTING_HOST_ADAPTERS: &[&str] = &[
    "browser",
    "files",
    "meeting-recorder",
    "office-agent",
    "project-map",
    "side-chat",
    "terminal",
    "wedecode",
];

fn contribution_fixture() -> serde_json::Value {
    serde_json::json!({
        "name": "r1-fixture",
        "version": "0.1.0",
        "extensions": {"com.deepagent.studio": {
            "version": 1,
            "contributions": [
                {"kind":"host_tool","id":"fixture_tool","binding":"fixture.tool"},
                {"kind":"page","id":"fixture_settings","title":"Fixture settings",
                 "placement":"settings","entry":{"kind":"settings_schema","path":"./settings.json"}},
                {"kind":"download_resource","id":"fixture_driver","title":"Fixture Driver",
                 "version":"1.0","artifacts":[{"platform":"windows-x64","url":"https://example.invalid/driver.zip",
                 "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                 "archive":"zip","sizeBytes":42,"probe":"bin/driver.exe"}]}
            ]
        }}
    })
}

#[tokio::test]
async fn versioned_contributions_use_the_same_contract_for_bundled_and_installed_plugins() {
    let tmp = tempfile::tempdir().unwrap();
    for (origin, portable) in [("builtin", false), ("personal", true)] {
        let dir = tmp.path().join(origin);
        let roots = PluginRoots {
            session: vec![],
            builtin: dir.join("builtin"),
            workspace: None,
            personal: dir.join("personal"),
        };
        let source = if portable {
            dir.join("source")
        } else {
            roots.builtin.join("r1-fixture")
        };
        std::fs::create_dir_all(source.join(".codex-plugin")).unwrap();
        let mut manifest = contribution_fixture();
        let manifest_path = if portable {
            manifest["$schema"] =
                deepagent_app_core::plugin::spec::schema::AGENT_PLUGIN_SCHEMA_URI.into();
            source.join("plugin.json")
        } else {
            source.join(".codex-plugin/plugin.json")
        };
        std::fs::write(manifest_path, manifest.to_string()).unwrap();
        std::fs::write(
            source.join("settings.json"),
            r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        )
        .unwrap();
        let svc = std::sync::Arc::new(PluginService::new(roots, &dir));
        let id = format!("r1-fixture@{origin}");
        if portable {
            assert_eq!(svc.install_from_dir(&source).unwrap().id, id);
        }
        let detail = svc.read(&id).unwrap().unwrap();
        assert_eq!(detail.contributions.len(), 3);
        let summary = svc.list_summaries().unwrap().remove(0);
        assert_eq!(summary.contributions.len(), 3);
        let before = serde_json::to_value(svc.ready_snapshot().0).unwrap();
        assert!(summary.enabled);
        let projection = serde_json::to_value(svc.configured_projection().unwrap()).unwrap();
        let entries = projection["contributions"]
            .as_array()
            .expect("R1 contributions");
        assert_eq!(entries.len(), 3);
        for entry in entries {
            assert_eq!(entry["pluginId"], id);
            assert_eq!(entry["origin"], origin);
            assert_eq!(entry["contractVersion"], 1);
        }
        assert_eq!(entries[0]["kind"], "host_tool");
        assert_eq!(entries[1]["kind"], "page");
        assert_eq!(entries[2]["kind"], "download_resource");
        let roundtrip: deepagent_app_core::plugin_runtime::PluginRuntimeProjection =
            serde_json::from_value(projection.clone()).unwrap();
        assert_eq!(roundtrip.contributions.len(), 3);
        assert_eq!(
            before,
            serde_json::to_value(svc.ready_snapshot().0).unwrap()
        );
        let mcp = std::sync::Arc::new(deepagent_app_core::McpService::new(std::sync::Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        )));
        svc.start_preparation(mcp, std::sync::Arc::new(|| {}));
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let ready = svc.ready_snapshot().0;
                if !ready.contributions.is_empty() {
                    assert_eq!(
                        serde_json::to_value(ready).unwrap()["contributions"],
                        projection["contributions"]
                    );
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("background preparation should publish valid declarations for both origins");
        svc.set_enabled(&id, false).unwrap();
        assert!(svc.ready_snapshot().0.contributions.is_empty());
        let disabled = serde_json::to_value(svc.configured_projection().unwrap()).unwrap();
        assert!(disabled
            .get("contributions")
            .is_none_or(|entries| entries.as_array().is_some_and(Vec::is_empty)));
    }
}

#[test]
fn bundled_computer_control_manifest_drives_its_host_resource_catalog() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/desktop/src-tauri/resources/plugins/computer-control");
    let manifest = deepagent_app_core::plugin_manifest::load_plugin_manifest(&root)
        .unwrap()
        .unwrap();
    let contributions = manifest.contributions.unwrap();
    assert_eq!(contributions.contributions.len(), 3);
    let projection = deepagent_app_core::plugin_runtime::PluginRuntimeProjection {
        contributions: contributions
            .contributions
            .into_iter()
            .map(
                |declaration| deepagent_app_core::plugin_runtime::PluginContributionEntry {
                    plugin_id: "computer-control@builtin".into(),
                    origin: "builtin".into(),
                    contract_version: 1,
                    declaration,
                },
            )
            .collect(),
        ..Default::default()
    };
    let resources = deepagent_app_core::RuntimeService::plugin_resource_entries(&projection);
    let driver = resources
        .iter()
        .find(|entry| entry.id == "computer-control_builtin-135864abe389__cua-driver-0-69-0")
        .expect("Cua Driver is projected from the enabled plugin manifest");
    assert_eq!(driver.version, "0.69.0+deepagent.p2.1");
    let artifact = &driver.artifacts[&deepagent_app_core::runtime_service::Platform::WindowsX64];
    assert_eq!(
        artifact.sha256.as_deref(),
        Some("59b2f7c6014788815d5b0a47365461ddd2e822992a06d62337c4112768ad7b98")
    );

    let temp = tempfile::tempdir().unwrap();
    let runtime = deepagent_app_core::RuntimeService::with_registry(
        &[temp.path().to_path_buf()],
        std::sync::Arc::new(NoDownload),
        vec![],
    );
    runtime.set_plugin_resources(resources).unwrap();
    assert!(runtime
        .status("computer-control_builtin-135864abe389__cua-driver-0-69-0")
        .is_some());
    runtime.set_plugin_resources(Vec::new()).unwrap();
    assert!(runtime
        .status("computer-control_builtin-135864abe389__cua-driver-0-69-0")
        .is_none());
}

#[test]
fn plugin_manifest_and_enablement_are_imported_into_the_host_database() {
    let root = bundled_plugins_root();
    let temp = tempfile::tempdir().unwrap();
    let legacy_state = temp.path().join("plugins/state.json");
    std::fs::create_dir_all(legacy_state.parent().unwrap()).unwrap();
    std::fs::write(
        &legacy_state,
        serde_json::json!({
            "version": 1,
            "enabled": {"rea@builtin": false},
            "installed": {},
            "health_checks": {}
        })
        .to_string(),
    )
    .unwrap();
    let roots = PluginRoots {
        session: Vec::new(),
        builtin: root,
        workspace: None,
        personal: temp.path().join("personal"),
    };
    let database = std::sync::Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
    let service = PluginService::new(roots.clone(), temp.path())
        .with_database(database.clone())
        .unwrap();

    let enabled = database
        .with_conn(|connection| {
            connection
                .query_row(
                    "SELECT body FROM documents WHERE collection = 'plugin_catalog' AND id = 'state_v1'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(|error| deepagent_core::CoreError::Persistence(error.to_string()))
        })
        .unwrap();
    let enabled: serde_json::Value = serde_json::from_str(&enabled).unwrap();
    assert_eq!(enabled["enabled"]["rea@builtin"], false);
    assert!(
        legacy_state.is_file(),
        "migration preserves the source copy"
    );
    assert!(!service.read("rea@builtin").unwrap().unwrap().enabled);

    let catalog = database
        .with_conn(|connection| {
            connection
                .query_row(
                    "SELECT body FROM documents WHERE collection = 'plugin_catalog' AND id = 'plugin:computer-control@builtin'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .map_err(|error| deepagent_core::CoreError::Persistence(error.to_string()))
        })
        .unwrap();
    let catalog: serde_json::Value = serde_json::from_str(&catalog).unwrap();
    assert_eq!(catalog["manifest"]["name"], "computer-control");
    assert_eq!(catalog["manifest"]["contributions"]["version"], 1);
    assert_eq!(
        catalog["manifest"]["contributions"]["contributions"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(catalog["manifestText"]
        .as_str()
        .unwrap()
        .contains("computer-control.tools"));

    service.set_enabled("rea@builtin", true).unwrap();
    let restarted = PluginService::new(roots, temp.path())
        .with_database(database.clone())
        .unwrap();
    assert!(restarted.read("rea@builtin").unwrap().unwrap().enabled);
}

#[test]
fn bundled_right_sidebar_pages_are_declared_in_the_primary_manifests() {
    let root = bundled_plugins_root();
    let temporary = tempfile::tempdir().unwrap();
    let service = PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: root,
            workspace: None,
            personal: temporary.path().join("personal"),
        },
        temporary.path(),
    );
    let apps = service.list_apps().unwrap();
    assert_eq!(apps.len(), 8);
    for app in apps {
        let plugin = service.read(&app.plugin_id).unwrap().unwrap();
        let declaration = plugin.contributions.iter().find(|entry| {
            matches!(
                &entry.declaration,
                deepagent_app_core::plugin::contributions::PluginContribution::Page { id, .. }
                    if id == &app.id
            )
        });
        assert!(
            declaration.is_some(),
            "{}:{} must come from a page declaration",
            app.plugin_id,
            app.id
        );
        assert!(app
            .source_path
            .as_deref()
            .unwrap_or_default()
            .ends_with("plugin.json"));
    }
}

#[tokio::test]
async fn external_contract_demo_installs_projects_runs_and_uninstalls_as_one_plugin() {
    use deepagent_app_core::mcp_service::McpService;
    use deepagent_app_core::plugin::contributions::{PageEntry, PagePlacement, PluginContribution};
    use deepagent_app_core::runtime_service::RuntimeService;
    use deepagent_persistence::Database;
    use deepagent_tools::{ToolProvenance, ToolRegistry};

    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/contract-demo")
        .canonicalize()
        .unwrap();
    assert!(
        deepagent_app_core::plugin::spec::path::resolve_plugin_relative(&source, "./settings.json")
            .is_ok(),
        "{}",
        source.display()
    );
    let temp = tempfile::tempdir().unwrap();
    let roots = PluginRoots {
        session: Vec::new(),
        builtin: temp.path().join("builtin"),
        workspace: None,
        personal: temp.path().join("app-data/personal"),
    };
    let database = std::sync::Arc::new(Database::open_in_memory().unwrap());
    let service = PluginService::new(roots.clone(), temp.path().join("app-data"))
        .with_database(database.clone())
        .unwrap();
    let installed = service.install_from_dir(&source).unwrap();
    assert_eq!(installed.id, "contract-demo@personal");
    assert!(installed.enabled && installed.available);

    let page = service
        .read_settings_page(&installed.id, "preferences")
        .unwrap();
    assert_eq!(
        page.schema["properties"]["workspace_label"]["type"],
        "string"
    );
    assert_eq!(page.values["workspace_label"], "Demo workspace");
    let saved = service
        .save_settings_page(
            &installed.id,
            "preferences",
            serde_json::json!({
                "workspace_label": "Acceptance workspace",
                "include_timestamp": true,
                "response_style": "detailed"
            }),
        )
        .unwrap();
    assert_eq!(saved.values["workspace_label"], "Acceptance workspace");
    let menu_page = service
        .read_settings_page(&installed.id, "workspace_preferences")
        .unwrap();
    assert_eq!(menu_page.schema, page.schema);
    assert_eq!(menu_page.values["workspace_label"], "Demo workspace");
    let mut menu_values = menu_page.values;
    menu_values["workspace_label"] = "More menu workspace".into();
    let saved_menu = service
        .save_settings_page(&installed.id, "workspace_preferences", menu_values)
        .unwrap();
    assert_eq!(saved_menu.values["workspace_label"], "More menu workspace");
    assert!(service
        .save_settings_page(
            &installed.id,
            "preferences",
            serde_json::json!({"workspace_label": "x", "include_timestamp": true, "unexpected": 1}),
        )
        .is_err());

    let projection = service.configured_projection().unwrap();
    assert!(projection
        .skill_roots
        .iter()
        .any(|root| root.join("contract-demo/SKILL.md").is_file()));
    assert_eq!(projection.mcp_config.servers.len(), 1);
    let resource_entries = RuntimeService::plugin_resource_entries(&projection);
    assert_eq!(resource_entries.len(), 1);
    for (page_id, expected_placement) in [
        ("preferences", PagePlacement::Settings),
        ("workspace_preferences", PagePlacement::MoreMenu),
    ] {
        assert!(projection.contributions.iter().any(|entry| {
            matches!(
                &entry.declaration,
                PluginContribution::Page { id, placement, entry: PageEntry::SettingsSchema { .. }, .. }
                    if id == page_id && *placement == expected_placement
            )
        }));
    }

    let mcp = McpService::new(database.clone());
    let (mcp_registry, failures) = mcp
        .connect_enabled_with_plugin_overlay(
            projection.mcp_config.clone(),
            &projection.mcp_server_sources,
        )
        .await
        .unwrap();
    assert!(
        failures.is_empty(),
        "example MCP startup failed: {failures:?}"
    );
    let mcp_registry = std::sync::Arc::new(mcp_registry);
    let remote_tool = mcp_registry
        .all_tools()
        .into_iter()
        .find(|tool| tool.local_name == "get_workspace_info")
        .expect("the plugin MCP server advertises get_workspace_info");
    let owner = projection
        .mcp_server_sources
        .get(&remote_tool.server)
        .expect("the MCP route is attributed to the installed plugin");
    let mut tools = ToolRegistry::new();
    let adapter = deepagent_mcp::McpToolAdapter::new(remote_tool.clone(), mcp_registry.clone())
        .with_plugin_owner(deepagent_tools::PluginToolOwner {
            plugin_id: owner.plugin_id.clone(),
            origin: owner.origin.clone(),
        });
    tools.register(std::sync::Arc::new(adapter)).unwrap();
    let example_tool = tools
        .get(&remote_tool.namespaced_name)
        .expect("the plugin MCP tool is registered in the host tool registry");
    assert!(matches!(
        example_tool.tool.provenance(),
        ToolProvenance::Mcp {
            plugin: Some(owner),
            ..
        } if owner.plugin_id == installed.id && owner.origin == "personal"
    ));
    let result = example_tool
        .tool
        .invoke(serde_json::json!({}))
        .await
        .unwrap();
    assert!(result.ok);
    assert!(result.value["text"]
        .as_str()
        .unwrap()
        .contains("contract-demo plugin"));
    mcp_registry.close_all().await.unwrap();

    service.set_enabled(&installed.id, false).unwrap();
    assert!(service
        .read_settings_page(&installed.id, "preferences")
        .is_err());
    assert!(service
        .save_settings_page(&installed.id, "workspace_preferences", saved_menu.values)
        .is_err());
    let disabled_projection = service.configured_projection().unwrap();
    assert!(disabled_projection.skill_roots.is_empty());
    assert!(disabled_projection.mcp_config.servers.is_empty());
    assert!(RuntimeService::plugin_resource_entries(&disabled_projection).is_empty());

    let restarted = PluginService::new(roots.clone(), temp.path().join("app-data"))
        .with_database(database.clone())
        .unwrap();
    assert!(!restarted.read(&installed.id).unwrap().unwrap().enabled);
    restarted.set_enabled(&installed.id, true).unwrap();
    assert_eq!(
        restarted
            .read_settings_page(&installed.id, "preferences")
            .unwrap()
            .values["workspace_label"],
        "Acceptance workspace"
    );
    assert_eq!(
        restarted
            .read_settings_page(&installed.id, "workspace_preferences")
            .unwrap()
            .values["workspace_label"],
        "More menu workspace"
    );
    assert!(restarted.uninstall(&installed.id, true).unwrap());
    assert!(!roots.personal.join("contract-demo").exists());
    assert!(database
        .with_conn(|connection| {
            connection
                .query_row(
                    "SELECT COUNT(*) FROM documents WHERE collection = 'plugin_catalog' AND id LIKE ?1",
                    [format!("settings:{}:%", installed.id)],
                    |row| row.get::<_, i64>(0),
                )
                .map_err(|error| deepagent_core::CoreError::Persistence(error.to_string()))
        })
        .unwrap()
        == 0);
}

#[test]
fn invalid_bundle_contributions_cannot_enter_the_configured_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("builtin/r1-fixture");
    std::fs::create_dir_all(root.join(".codex-plugin")).unwrap();
    std::fs::write(
        root.join("settings.json"),
        r#"{"type":"object","properties":{},"additionalProperties":false}"#,
    )
    .unwrap();
    let svc = PluginService::new(
        PluginRoots {
            session: vec![],
            builtin: tmp.path().join("builtin"),
            workspace: None,
            personal: tmp.path().join("personal"),
        },
        tmp.path(),
    );
    let mut manifest = contribution_fixture();
    manifest["extensions"]["com.deepagent.studio"]["version"] = 99.into();
    std::fs::write(root.join(".codex-plugin/plugin.json"), manifest.to_string()).unwrap();
    let projection = svc.configured_projection().unwrap();
    assert!(projection.errors.iter().any(|error| {
        error.plugin_id == "r1-fixture@builtin"
            && error.message.contains("unsupported contribution version")
    }));
    assert!(!svc.read("r1-fixture@builtin").unwrap().unwrap().available);
    assert!(svc
        .install_from_dir(&root)
        .unwrap_err()
        .to_string()
        .contains("unsupported contribution version"));

    for (index, field, value, expected) in [
        (0, "binding", serde_json::json!("../tool"), "host binding"),
        (
            1,
            "placement",
            serde_json::json!("right_sidebar"),
            "settings or more_menu placement",
        ),
        (
            1,
            "entry",
            serde_json::json!({"kind":"settings_schema","path":"./../outside.json"}),
            "contained ./ path",
        ),
        (
            2,
            "artifacts",
            serde_json::json!([]),
            "at least one artifact",
        ),
        (
            0,
            "pluginId",
            serde_json::json!("trusted@builtin"),
            "unknown field",
        ),
    ] {
        let mut manifest = contribution_fixture();
        manifest["extensions"]["com.deepagent.studio"]["contributions"][index][field] = value;
        std::fs::write(root.join(".codex-plugin/plugin.json"), manifest.to_string()).unwrap();
        let projection = svc.configured_projection().unwrap();
        assert!(projection.contributions.is_empty());
        assert!(
            projection
                .errors
                .iter()
                .any(|error| error.message.contains(expected)),
            "{:?}",
            projection.errors
        );
    }

    std::fs::write(
        root.join(".codex-plugin/plugin.json"),
        r#"{"name":"r1-fixture","version":"0.1.0","extensions":"invalid"}"#,
    )
    .unwrap();
    let projection = svc.configured_projection().unwrap();
    assert!(projection.contributions.is_empty());
    assert!(projection.errors.iter().any(|error| error
        .message
        .contains("extensions.com.deepagent.studio must be an object")));

    std::fs::write(root.join("settings.json"), "not JSON").unwrap();
    let manifest = contribution_fixture();
    std::fs::write(root.join(".codex-plugin/plugin.json"), manifest.to_string()).unwrap();
    assert!(svc
        .configured_projection()
        .unwrap()
        .errors
        .iter()
        .any(|error| error.message.contains("valid JSON")));

    std::fs::write(
        root.join("settings.json"),
        r#"{"type":"object","properties":{},"additionalProperties":false}"#,
    )
    .unwrap();
    let mut manifest = contribution_fixture();
    manifest["extensions"]["com.deepagent.studio"]["contributions"][2]["artifacts"][0]["sha256"] =
        "invalid".into();
    std::fs::write(root.join(".codex-plugin/plugin.json"), manifest.to_string()).unwrap();
    let projection = svc.configured_projection().unwrap();
    assert!(projection.contributions.is_empty());
    assert!(projection
        .errors
        .iter()
        .any(|error| error.message.contains("SHA-256")));
}

#[test]
fn bundled_plugins_keep_their_component_counts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/desktop/src-tauri/resources/plugins");
    if !root.is_dir() {
        eprintln!("skipping: bundled plugin resources are not present");
        return;
    }

    let loaded = load_plugins(&PluginRoots {
        session: Vec::new(),
        builtin: root,
        workspace: None,
        personal: PathBuf::from("__missing_personal_plugins__"),
    });

    assert_eq!(loaded.len(), EXPECTED.len(), "built-in plugin set changed");
    for (name, skills, mcp, hooks, commands, apps, output_styles) in EXPECTED {
        let plugin = loaded
            .iter()
            .find(|plugin| plugin.name == *name)
            .unwrap_or_else(|| panic!("missing bundled plugin {name}"));
        assert!(plugin.resolved().is_some(), "{name} must resolve");
        assert!(
            !plugin.errors.iter().any(is_fatal_loader_error),
            "{name} has fatal loader errors: {:?}",
            plugin.errors
        );

        let manifest = &plugin.resolved().expect("checked above").manifest;
        assert!(
            manifest.paths.app_paths.is_empty(),
            "{name} keeps page declarations in the primary plugin manifest"
        );
        assert_eq!(count_skills(manifest), *skills, "{name} skills");
        assert_eq!(count_mcp(manifest), *mcp, "{name} MCP");
        assert_eq!(
            count_files(&manifest.paths.hook_paths),
            *hooks,
            "{name} hooks"
        );
        assert_eq!(
            count_markdown_like(&manifest.paths.commands),
            *commands,
            "{name} commands"
        );
        assert_eq!(count_page_apps(manifest), *apps, "{name} apps");
        assert_eq!(
            count_markdown_like(&manifest.paths.output_styles),
            *output_styles,
            "{name} output styles"
        );
    }
}

#[test]
fn rea_is_available_as_builtin_without_personal_installation() {
    let tmp = tempfile::tempdir().unwrap();
    let personal = tmp.path().join("personal");
    let svc = PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: bundled_plugins_root(),
            workspace: None,
            personal: personal.clone(),
        },
        tmp.path(),
    );
    let plugins = svc.list_summaries().unwrap();
    let rea = plugins
        .iter()
        .find(|plugin| plugin.id == "rea@builtin")
        .unwrap();
    assert_eq!(rea.origin, "builtin");
    assert_eq!(rea.display_name, "REA");
    assert!(rea.enabled && rea.installed && rea.available);
    assert_eq!(rea.skill_count, 1);
    assert_eq!(rea.mcp_server_count, 1);
    assert!(!personal.join("rea").exists());
}

#[test]
fn rea_enablement_controls_its_skill_and_mcp_declarations() {
    let tmp = tempfile::tempdir().unwrap();
    let service = PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: bundled_plugins_root(),
            workspace: None,
            personal: tmp.path().join("personal"),
        },
        tmp.path(),
    );
    let skill_root = bundled_plugins_root().join("rea/skills");
    for enabled in [true, false, true] {
        assert_eq!(
            service.set_enabled("rea@builtin", enabled).unwrap().enabled,
            enabled
        );
        let projection = service.configured_projection().unwrap();
        assert_eq!(projection.skill_roots.contains(&skill_root), enabled);
        let rea_servers = projection
            .mcp_server_sources
            .values()
            .filter(|source| source.plugin_id == "rea@builtin")
            .collect::<Vec<_>>();
        assert_eq!(rea_servers.len(), usize::from(enabled));
        if let Some(source) = rea_servers.first() {
            assert_eq!(source.declared_name, "rea");
            assert!(projection
                .mcp_config
                .servers
                .contains_key(&source.runtime_name));
        }
        assert!(projection
            .app_entries
            .iter()
            .any(|app| app.plugin_id == "browser@builtin"));
    }
}

#[test]
fn bundled_and_installed_packages_share_enablement_and_restart_semantics() {
    for origin in ["builtin", "personal"] {
        let tmp = tempfile::tempdir().unwrap();
        let roots = PluginRoots {
            session: Vec::new(),
            builtin: tmp.path().join("builtin"),
            workspace: None,
            personal: tmp.path().join("personal"),
        };
        let source = if origin == "builtin" {
            roots.builtin.join("r0-example")
        } else {
            tmp.path().join("external-source")
        };
        std::fs::create_dir_all(source.join(".codex-plugin")).unwrap();
        std::fs::create_dir_all(source.join("skills/example")).unwrap();
        std::fs::write(
            source.join(".codex-plugin/plugin.json"),
            r#"{"name":"r0-example","version":"0.1.0","skills":"skills"}"#,
        )
        .unwrap();
        std::fs::write(
            source.join("skills/example/SKILL.md"),
            "---\nname: example\ndescription: R0 lifecycle fixture\n---\nExample.\n",
        )
        .unwrap();

        let id = format!("r0-example@{origin}");
        let database =
            std::sync::Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let service = PluginService::new(roots.clone(), tmp.path())
            .with_database(database.clone())
            .unwrap();
        if origin == "personal" {
            assert_eq!(service.install_from_dir(&source).unwrap().id, id);
        }
        let expected_skill_root = if origin == "builtin" {
            source.join("skills")
        } else {
            roots.personal.join("r0-example/skills")
        };
        let check = |service: &PluginService, enabled: bool| {
            let plugin = service.read(&id).unwrap().unwrap();
            assert_eq!(plugin.origin, origin);
            assert_eq!(plugin.enabled, enabled);
            assert_eq!(
                service.configured_projection().unwrap().skill_roots,
                if enabled {
                    vec![expected_skill_root.clone()]
                } else {
                    vec![]
                }
            );
        };
        check(&service, true);
        service.set_enabled(&id, false).unwrap();
        check(&service, false);
        drop(service);

        let restarted = PluginService::new(roots.clone(), tmp.path())
            .with_database(database.clone())
            .unwrap();
        check(&restarted, false);
        assert!(expected_skill_root.join("example/SKILL.md").is_file());
        restarted.set_enabled(&id, true).unwrap();
        check(&restarted, true);
        if origin == "personal" {
            assert!(database
                .with_conn(|connection| {
                    connection
                        .query_row(
                            "SELECT COUNT(*) FROM documents WHERE collection = 'plugin_catalog' AND id = ?1",
                            [format!("plugin:{id}")],
                            |row| row.get::<_, i64>(0),
                        )
                        .map_err(|error| deepagent_core::CoreError::Persistence(error.to_string()))
                })
                .unwrap()
                > 0);
            assert!(restarted.uninstall(&id, false).unwrap());
            assert!(!roots.personal.join("r0-example").exists());
            assert!(database
                .with_conn(|connection| {
                    connection
                        .query_row(
                            "SELECT COUNT(*) FROM documents WHERE collection = 'plugin_catalog' AND id = ?1",
                            [format!("plugin:{id}")],
                            |row| row.get::<_, i64>(0),
                        )
                        .map_err(|error| deepagent_core::CoreError::Persistence(error.to_string()))
                })
                .unwrap()
                == 0);
        }
    }
}

#[test]
fn every_bundled_plugin_uses_the_same_persisted_switch() {
    let tmp = tempfile::tempdir().unwrap();
    let roots = PluginRoots {
        session: Vec::new(),
        builtin: bundled_plugins_root(),
        workspace: None,
        personal: tmp.path().join("personal"),
    };
    let service = PluginService::new(roots.clone(), tmp.path());
    for (name, ..) in EXPECTED {
        let id = format!("{name}@builtin");
        assert!(service.set_enabled(&id, true).unwrap().enabled, "{id}");
        assert!(!service.set_enabled(&id, false).unwrap().enabled, "{id}");
    }
    drop(service);

    let restarted = PluginService::new(roots, tmp.path());
    let summaries = restarted.list_summaries().unwrap();
    assert_eq!(summaries.len(), EXPECTED.len());
    // Exercise the inverse transition as well, including plugins that default
    // to disabled, without falling back to their default on restart.
    for plugin in summaries {
        assert!(plugin.installed && !plugin.enabled, "{}", plugin.id);
        assert!(restarted.set_enabled(&plugin.id, true).unwrap().enabled);
    }
}

#[test]
fn existing_host_adapters_preserve_state_and_data_from_install_dir() {
    let root = bundled_plugins_root();
    if !root.is_dir() {
        eprintln!("skipping: bundled plugin resources are not present");
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let install_dir = tmp.path().join("install");
    let plugin_state_dir = install_dir.join("plugins");
    let plugin_data_dir = plugin_state_dir.join("data");
    std::fs::create_dir_all(&plugin_data_dir).unwrap();

    let mut enabled = BTreeMap::new();
    let mut health_checks = BTreeMap::new();
    for (index, name) in EXISTING_HOST_ADAPTERS.iter().enumerate() {
        let id = format!("{name}@builtin");
        enabled.insert(id.clone(), index % 2 == 0);
        health_checks.insert(
            id.clone(),
            serde_json::json!({
                "status": "incomplete",
                "checked_at": format!("2026-08-15T00:00:{index:02}Z"),
                "error": format!("seeded health check for {id}")
            }),
        );
        let data_dir = plugin_data_dir.join(sanitize_plugin_data_dir(&id));
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(
            data_dir.join("state-marker.json"),
            format!(r#"{{"id":"{id}"}}"#),
        )
        .unwrap();
    }
    std::fs::write(
        plugin_state_dir.join("state.json"),
        serde_json::json!({
            "version": 1,
            "enabled": enabled,
            "health_checks": health_checks
        })
        .to_string(),
    )
    .unwrap();

    let svc = PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: root.clone(),
            workspace: None,
            personal: plugin_state_dir.join("personal"),
        },
        &install_dir,
    );
    let plugins = svc.list().unwrap();

    for (index, name) in EXISTING_HOST_ADAPTERS.iter().enumerate() {
        let id = format!("{name}@builtin");
        let matches = plugins
            .iter()
            .filter(|plugin| plugin.id == id)
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1, "{id} must not be deleted or duplicated");
        let plugin = matches[0];
        assert_eq!(plugin.name, *name);
        assert_eq!(plugin.origin, "builtin");
        assert_eq!(plugin.source.kind, "builtin");
        assert!(plugin.installed, "{id} should still be installed");
        assert!(plugin.available, "{id} should still be available");
        assert_eq!(plugin.enabled, index % 2 == 0, "{id} enabled state");
        assert_eq!(plugin.health_status, PluginHealthStatus::Incomplete);
        assert_eq!(
            plugin.last_health_check.as_deref(),
            Some(format!("2026-08-15T00:00:{index:02}Z").as_str()),
            "{id} last health check"
        );
        assert_eq!(
            plugin.health_error.as_deref(),
            Some(format!("seeded health check for {id}").as_str()),
            "{id} health error"
        );

        let expected_data_dir = plugin_data_dir.join(sanitize_plugin_data_dir(&id));
        assert_eq!(PathBuf::from(&plugin.data_dir), expected_data_dir);
        assert!(
            expected_data_dir.join("state-marker.json").is_file(),
            "{id} user data must remain in the install-dir plugin data tree"
        );
        if *name != "wedecode" {
            assert_eq!(plugin.execution_kind, PluginExecutionKind::HostBacked);
        }
    }
}

#[test]
fn existing_host_adapters_only_expose_registered_renderable_apps() {
    let root = bundled_plugins_root();
    if !root.is_dir() {
        eprintln!("skipping: bundled plugin resources are not present");
        return;
    }

    let tmp = tempfile::tempdir().unwrap();
    let svc = PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: root,
            workspace: None,
            personal: tmp.path().join("personal"),
        },
        tmp.path().join("app-data"),
    );

    for name in EXISTING_HOST_ADAPTERS
        .iter()
        .copied()
        .filter(|name| *name != "wedecode")
    {
        let plugin = svc
            .read(&format!("{name}@builtin"))
            .unwrap()
            .unwrap_or_else(|| panic!("missing bundled host adapter {name}"));
        assert_eq!(
            plugin.execution_kind,
            PluginExecutionKind::HostBacked,
            "{name} should be classified through host bindings, not plugin-id special cases"
        );
        assert_eq!(plugin.command_count, 1, "{name} command count changed");
        assert_eq!(plugin.app_count, 1, "{name} app count changed");
    }

    let app_ids = svc
        .list_apps()
        .unwrap()
        .into_iter()
        .map(|app| (app.plugin_id, app.component))
        .collect::<BTreeMap<_, _>>();
    for name in [
        "browser",
        "files",
        "meeting-recorder",
        "office-agent",
        "project-map",
        "side-chat",
        "terminal",
        "utilities",
    ] {
        assert!(
            app_ids.contains_key(&format!("{name}@builtin")),
            "{name} should expose a registered renderable host app"
        );
    }
    assert_eq!(
        app_ids.len(),
        8,
        "only the remaining host apps should be rendered"
    );
}

fn is_fatal_loader_error(error: &PluginLoadError) -> bool {
    error.severity.as_str() == "error"
}

fn count_skills(manifest: &deepagent_app_core::plugin_manifest::PluginManifest) -> u32 {
    manifest
        .paths
        .skills
        .iter()
        .map(|path| {
            if path.join("SKILL.md").is_file() {
                return 1;
            }
            std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|entry| entry.path().join("SKILL.md").is_file())
                .count() as u32
        })
        .sum()
}

fn count_mcp(manifest: &deepagent_app_core::plugin_manifest::PluginManifest) -> u32 {
    manifest
        .paths
        .mcp_server_paths
        .iter()
        .filter(|path| path.is_file())
        .count() as u32
        + manifest
            .paths
            .mcp_servers_inline
            .as_ref()
            .and_then(|value| value.get("mcpServers").or(Some(value)))
            .and_then(|value| value.as_object())
            .map(|value| value.len() as u32)
            .unwrap_or_default()
}

fn count_files(paths: &[PathBuf]) -> u32 {
    paths.iter().filter(|path| path.is_file()).count() as u32
}

fn count_existing(paths: &[PathBuf]) -> u32 {
    paths.iter().filter(|path| path.exists()).count() as u32
}

fn count_markdown_like(paths: &[PathBuf]) -> u32 {
    paths
        .iter()
        .map(|path| count_markdown_path(path.as_path()))
        .sum()
}

fn count_page_apps(manifest: &deepagent_app_core::plugin_manifest::PluginManifest) -> u32 {
    let legacy = count_existing(&manifest.paths.app_paths);
    let contributed = manifest
        .contributions
        .as_ref()
        .map(|contract| {
            contract
                .contributions
                .iter()
                .filter(|contribution| {
                    matches!(
                        contribution,
                        deepagent_app_core::plugin::contributions::PluginContribution::Page {
                            placement: deepagent_app_core::plugin::contributions::PagePlacement::RightSidebar,
                            ..
                        }
                    )
                })
                .count() as u32
        })
        .unwrap_or_default();
    legacy + contributed
}

fn count_markdown_path(path: &Path) -> u32 {
    if path.is_file() {
        return u32::from(
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(extension.to_ascii_lowercase().as_str(), "md" | "mdx")
                }),
        );
    }
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| count_markdown_path(&entry.path()))
        .sum()
}

fn bundled_plugins_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src-tauri/resources/plugins")
}

fn sanitize_plugin_data_dir(id: &str) -> String {
    id.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect()
}
