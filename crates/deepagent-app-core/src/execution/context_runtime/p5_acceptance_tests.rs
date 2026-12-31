//! Acceptance uses production replay over an isolated copy, never a fabricated
//! replacement for the user's historical conversation.
use super::*;
use deepagent_core::clock::SystemClock;
use deepagent_core::id::SessionId;
use deepagent_persistence::event_store::EventStore;

#[tokio::test]
async fn p5_failed_observation_and_context_attachment_replay_exactly_without_ui_turns() {
    use deepagent_runtime::{Agent, ContextSurfacePersistence, ModelAgent, Observation};
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path().join("surface.db")).unwrap());
    let mut session = deepagent_session::Session::create(&db, &SystemClock, None).unwrap();
    let sid = session.id();
    let input = vec![ResponseInputItem::FunctionCall {
        call_id: "failed".into(),
        name: "bash".into(),
        arguments: "{}".into(),
    }];
    session.append_response_item(input[0].clone()).unwrap();
    session
        .append_response_item(ResponseInputItem::FunctionCallOutput {
            call_id: "failed".into(),
            output: "raw failure".into(),
        })
        .unwrap();
    let store = Arc::new(SessionSurfaceStore {
        db: db.clone(),
        session_id: sid,
    });
    let reminder = ResponseInputItem::Message {
        role: "user".into(),
        content: deepagent_context::reminder::wrap("synthetic host reminder"),
    };
    store.record_context_attachment(&reminder).unwrap();
    let transport = Arc::new(deepagent_models::MockTransport::new(
        crate::sdk_http_fixture::complete(),
    ));
    let client = Arc::new(ModelClient::new(
        transport,
        deepagent_models::ModelConfig::deepseek("synthetic"),
    ));
    let mut agent = ModelAgent::new(client, "fixture-model", "stable", "current", vec![])
        .with_response_history(input)
        .with_surface_persistence(store);
    agent
        .think(
            0,
            &[Observation {
                tool: "bash".into(),
                call_id: Some("failed".into()),
                ok: false,
                output: serde_json::json!({"error":"synthetic failure","exit_code":7}),
                raw_output: None,
                content: vec![],
            }],
        )
        .await
        .unwrap();
    let live = agent
        .conversation()
        .iter()
        .find_map(|item| match item {
            message if message.tool_call_id.as_deref() == Some("failed") => {
                Some(message.content.clone())
            }
            _ => None,
        })
        .unwrap();
    drop(agent);
    drop(session);
    drop(db);
    let reopened = Arc::new(Database::open(temp.path().join("surface.db")).unwrap());
    let events = EventStore::new(&reopened).load_session(sid).unwrap();
    let replay = crate::input_runtime::response_items_from_events(&events);
    assert!(replay.contains(&reminder));
    let restored = replay
        .iter()
        .find_map(|item| match item {
            ResponseInputItem::FunctionCallOutput { call_id, output } if call_id == "failed" => {
                Some(output)
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(live, restored.text());
    assert!(!restored.text().contains("recovery_hint"));
    let ui = crate::service::AppService::from_shared(reopened)
        .session_conversation(&sid.to_string())
        .unwrap();
    assert!(
        !ui.iter().any(|message| message.role == "user"),
        "host reminder must not invent a user turn"
    );
}

#[cfg(windows)]
#[tokio::test]
async fn p5_real_commands_publish_bounded_artifact_and_read_by_range() {
    use deepagent_builtins::bash_tool::{BashTool, CommandExecutor};
    use deepagent_runtime::{
        ToolArtifactPersistence, ToolExecutionPipeline, ToolResultBudgetConfig,
    };
    use deepagent_tools::permission::{Permission, PermissionSet};
    use deepagent_tools::{ToolInvocation, ToolRegistry};
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path().join("commands.db")).unwrap());
    let mut session = deepagent_session::Session::create(&db, &SystemClock, None).unwrap();
    let sid = session.id();
    deepagent_persistence::run_store::RunStore::new(&db)
        .create("commands", &sid.to_string(), None, 1)
        .unwrap();
    let mut registry = ToolRegistry::new();
    // Runtime discovery is preparation, not the process/capture budget under
    // test. Keep its cache isolated and warm it before starting that clock.
    let broker = Arc::new(crate::RuntimeBroker::new(Arc::new(
        crate::RuntimeService::new(
            &[temp.path().join("runtimes")],
            Arc::new(crate::UnavailableDownloader),
        )
        .with_state_root(temp.path()),
    )));
    let prepared = std::time::Instant::now();
    broker.build_process_environment(Some(temp.path()));
    eprintln!(
        "p5_runtime_preparation_ms={}",
        prepared.elapsed().as_millis()
    );
    let executor: Arc<dyn CommandExecutor> =
        Arc::new(crate::tool_runtime::RuntimeCommandExecutor::new(
            Arc::new(crate::sandbox_backend::SandboxBackendCommandExecutor::new(
                Arc::new(crate::sandbox_backend::DirectSandboxBackend::new()),
                temp.path(),
                crate::settings::SandboxMode::FullAccess,
            )),
            broker,
            temp.path(),
        ));
    registry
        .register(Arc::new(BashTool::new(
            executor,
            temp.path().to_string_lossy(),
            [
                "Write-Output".to_owned(),
                "Write-Error".into(),
                "Start-Sleep".into(),
            ],
        )))
        .unwrap();
    let pipeline = ToolExecutionPipeline::new(
        &registry,
        sid,
        PermissionSet::from_iter_perms([Permission::ShellSafe]),
    )
    .with_auto_approve(true)
    .with_execution_controls(
        Arc::new(AtomicBool::new(false)),
        std::time::Duration::from_secs(10),
    )
    .with_result_policy(
        ToolResultBudgetConfig {
            max_tokens: 100,
            preview_tokens: 30,
            output_dir: temp.path().join("results"),
            ..Default::default()
        },
        None,
    )
    .with_artifact_persistence(Some(ToolArtifactPersistence::new(db.clone(), "commands")));
    let cases = [
        ("short", "Write-Output 'P5_SHORT'", true),
        (
            "large",
            "Write-Output ('HEAD' + ('x' * 100000) + 'TAIL')",
            true,
        ),
        ("failed", "Write-Error 'P5_FAILURE'; exit 7", false),
        ("timeout", "Start-Sleep -Seconds 20", false),
    ];
    for (id, command, success) in cases {
        let result = pipeline
            .execute(
                ToolInvocation::new(
                    "bash",
                    serde_json::json!({"command":command,"shell":"powershell"}),
                )
                .with_id(id),
            )
            .await
            .unwrap();
        assert_eq!(result.output.ok, success, "{id}: {:?}", result.output);
        assert!(result.duration_ms < 15_000, "{id}");
        if id == "large" {
            assert!(result.output.truncated);
            let file = result.output.value["saved_path"].as_str().unwrap();
            let artifact = result.output.value["artifact_id"].as_str().unwrap();
            let bytes = std::fs::read(file).unwrap();
            assert!(bytes.len() > 100_000);
            let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert!(original["stdout"].as_str().unwrap().contains("HEAD"));
            assert!(original["stdout"].as_str().unwrap().contains("TAIL"));
            assert!(result.output.value.to_string().len() < 2000);
            assert!(
                deepagent_persistence::artifact_store::ArtifactStore::new(&db)
                    .get(artifact)
                    .unwrap()
                    .is_some()
            );
            use deepagent_tools::Tool;
            let reader = deepagent_builtins::file_tools::ReadFileTool::new(
                deepagent_builtins::fs_guard::WorkspaceRoot::new(temp.path()),
            );
            let part = reader
                .invoke(serde_json::json!({"path":file,"offset":1,"limit":2}))
                .await
                .unwrap();
            assert!(part.ok);
            assert!(part.value.to_string().len() < bytes.len());
        }
        session
            .append(deepagent_core::event::EventPayload::ToolCallRequested {
                call: deepagent_core::message::ToolCall {
                    id: id.into(),
                    name: "bash".into(),
                    arguments: serde_json::json!({"command":command}),
                },
            })
            .unwrap();
        session
            .append(deepagent_core::event::EventPayload::ToolCallCompleted {
                call_id: id.into(),
                ok: result.output.ok,
                output: result.output.value,
                content: vec![],
                duration_ms: result.duration_ms,
            })
            .unwrap();
    }
    let events = EventStore::new(&db).load_session(sid).unwrap();
    let items = crate::input_runtime::response_items_from_events(&events);
    assert_eq!(
        items
            .iter()
            .filter(|item| item.client_tool_output_call_id().is_some())
            .count(),
        4
    );
}

#[test]
#[ignore = "reads the explicitly requested local historical session; metrics only"]
fn p5_target_history_replays_identically_after_database_reopen() {
    let source = crate::data_root::resolve_database_path().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("history.db");
    let live =
        rusqlite::Connection::open_with_flags(&source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    live.execute("VACUUM INTO ?1", [path.to_string_lossy().as_ref()])
        .unwrap();
    drop(live);
    let id: SessionId = "ses_01a24afc28c673d39a0fcdd9ff49d48b".parse().unwrap();
    let db = Database::open(&path).unwrap();
    let destination = db.session_memory_path(id).parent().unwrap().to_owned();
    let relative = destination.strip_prefix(db.data_root()).unwrap();
    let original = source.parent().unwrap().join(relative);
    assert!(
        original.is_dir(),
        "requested historical authority is absent"
    );
    std::fs::create_dir_all(&destination).unwrap();
    let mut source_hashes = BTreeMap::new();
    use sha2::{Digest, Sha256};
    for entry in std::fs::read_dir(&original).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file()
            && !entry.file_name().to_string_lossy().ends_with(".lock")
        {
            let bytes = std::fs::read(entry.path()).unwrap();
            source_hashes.insert(entry.file_name(), Sha256::digest(&bytes).to_vec());
            std::fs::write(destination.join(entry.file_name()), bytes).unwrap();
        }
    }
    let events = EventStore::new(&db).load_session(id).unwrap();
    assert!(
        !events.is_empty(),
        "SQLite metadata alone is not the event authority"
    );
    let first = crate::input_runtime::response_items_from_events(&events);
    assert!(!first.is_empty());
    let messages = crate::input_runtime::model_history_from_events(&events);
    let session = deepagent_session::Session::recover(&db, &SystemClock, id).unwrap();
    drop(session);
    drop(db);
    let reopened = Database::open(&path).unwrap();
    let restored = EventStore::new(&reopened).load_session(id).unwrap();
    assert_eq!(
        first,
        crate::input_runtime::response_items_from_events(&restored)
    );
    assert_eq!(
        messages,
        crate::input_runtime::model_history_from_events(&restored)
    );
    for (file, digest) in source_hashes {
        assert_eq!(
            Sha256::digest(std::fs::read(original.join(file)).unwrap()).as_slice(),
            digest
        );
    }
    println!(
        "{}",
        serde_json::json!({"kind":"p5_target_replay","events":events.len(),"native_items":first.len(),"messages":messages.len(),"cold_replay_equal":true,"source_unchanged":true})
    );
}
