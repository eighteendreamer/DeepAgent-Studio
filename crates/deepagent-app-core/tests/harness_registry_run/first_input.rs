//! Measure the actual ChatService first turn through the SDK on loopback.
//! Never print prompts, provider settings, request headers or response bodies.
use super::*;
use deepagent_app_core::{
    knowledge_service::KnowledgeService, settings::PersonalizationPatch,
    skills_service::SkillsService, CronService, ProjectMapService,
};
use deepagent_builtins::ToolSearchMode;
use deepagent_context::{HeuristicTokenizer, TokenCounter};
use deepagent_skills::{frontmatter, Skill, SkillManager, SkillOrigin};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const RULE: &str = "FIRST-INPUT-RULE";
const SKILL: &str = "first-input-skill";
const FILE: &str = "first-input-tree-marker.txt";
const QUERY: &str = "你好";
const ROUTES: [(&str, WireMode); 3] = [
    ("responses", WireMode::Responses),
    ("chat_completions", WireMode::ChatCompletions),
    ("messages", WireMode::Messages),
];

fn tools(body: &Value) -> BTreeMap<String, [usize; 2]> {
    let mut estimates = BTreeMap::new();
    for tool in body["tools"].as_array().unwrap() {
        let function = tool.get("function").unwrap_or(tool);
        let name = function["name"].as_str().unwrap();
        let tokens = HeuristicTokenizer.count(&tool.to_string());
        let description =
            HeuristicTokenizer.count(function["description"].as_str().unwrap_or_default());
        assert!(estimates
            .insert(name.to_owned(), [tokens, description])
            .is_none());
    }
    estimates
}

async fn measure(
    protocol: &str,
    mode: WireMode,
    search: ToolSearchMode,
    extended: bool,
    profile: &str,
    long_reply: bool,
) -> Value {
    let f = Fixture::new(protocol, None).await;
    let server = http_fixture::Fixture::start_routed(move |request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let events = if long_reply && body["tools"].as_array().is_some_and(|t| !t.is_empty()) {
            let text = "abcd".repeat(3200);
            let mut events = sse_protocol_fixture::start(mode);
            events.push(sse_protocol_fixture::delta(mode, &text, 1));
            events.extend(sse_protocol_fixture::finish(mode, &text, 2));
            events
        } else {
            text_events(mode)
        };
        http_fixture::Reply::sse(sse_protocol_fixture::encode(events))
    })
    .await;
    let mut route = provider(protocol);
    route.model_url = format!("{}/v1", server.url);
    f.db.save_harness_provider(&route).unwrap();
    f.settings
        .harness_models()
        .select_model("alpha", MODEL)
        .unwrap();
    f.settings.set_tool_search_mode(search).unwrap();
    f.settings
        .update_personalization(PersonalizationPatch {
            custom_instructions: Some(RULE.into()),
            ..Default::default()
        })
        .unwrap();
    let root = f.root.path();
    std::fs::write(root.join(FILE), "synthetic").unwrap();
    let mut manager = SkillManager::new(None, root.join("installed"));
    let fm = frontmatter::parse(
        "---\nname: Fixture\ndescription: Synthetic skill\n---\nPRIVATE-SKILL-BODY",
    );
    manager.register(Skill::from_frontmatter(SKILL, &fm, SkillOrigin::User).unwrap());
    let mut chat = ChatService::new(f.db.clone(), f.settings.clone(), Arc::new(Loopback), root)
        .with_skills(Arc::new(Mutex::new(SkillsService::from_manager(manager))));
    if extended {
        let store = Arc::new(KnowledgeService::open(root, &root.join("global")).unwrap());
        store.set_auto_capture(false);
        chat = chat
            .with_knowledge(store)
            .with_project_map(Arc::new(ProjectMapService::new()))
            .with_cron(Arc::new(CronService::new(root, f.chat.clone())));
        #[cfg(feature = "runtimes")]
        {
            use deepagent_app_core::runtime_service::{RuntimeService, UnavailableDownloader};
            let runtime = RuntimeService::with_registry(
                &[root.join("runtimes")],
                Arc::new(UnavailableDownloader),
                vec![],
            );
            chat = chat.with_office(Arc::new(deepagent_app_core::OfficeService::new(Arc::new(
                runtime,
            ))));
        }
    }
    let session = chat.create_session(None).unwrap();
    let mut options = selection("alpha", MODEL);
    options.permission_profile = Some(profile.into());
    let id = "first-input";
    let prepared = chat
        .admit_prepared_input(id, &session, QUERY, options)
        .unwrap();
    let estimate = Arc::new(Mutex::new(None));
    let capture = estimate.clone();
    chat.run_prepared(
        prepared,
        QUERY,
        move |event| {
            if let deepagent_runtime::RuntimeEvent::ContextUsage { snapshot } = event {
                if snapshot.tool_schema_tokens > 0 && snapshot.last_request_prompt_tokens.is_none()
                {
                    capture.lock().unwrap().get_or_insert(snapshot);
                }
            }
        },
        |_| panic!("unexpected tool approval"),
    )
    .await
    .unwrap();
    assert!(chat
        .maybe_generate_session_title_for_run(&session, id)
        .await
        .unwrap()
        .is_some());
    let requests = server.requests();
    let endpoint = match mode {
        WireMode::Responses => "responses",
        WireMode::ChatCompletions => "chat/completions",
        WireMode::Messages => "messages",
    };
    assert_eq!(requests.len(), 2, "{protocol} main and title");
    for request in requests.iter() {
        assert_eq!(request.line, format!("POST /v1/{endpoint} HTTP/1.1"));
    }
    let mut main: Value = serde_json::from_slice(&requests[0].body).unwrap();
    let title: Value = serde_json::from_slice(&requests[1].body).unwrap();
    let wire = main.to_string();
    let schemas = tools(&main);
    assert!(schemas.contains_key("skill_search"));
    // Guard the three largest fixed descriptions in this synthetic roster.
    // Real deployments can have additional agent types in the task help.
    let guidance: usize = ["task", "bash", "todo_write"]
        .iter()
        .map(|name| schemas[*name][1])
        .sum();
    assert!(guidance <= 1_300, "{protocol} guidance estimate {guidance}");
    let title_wire = title.to_string();
    let estimate = estimate.lock().unwrap().take().unwrap();
    let blocks: BTreeMap<_, _> = estimate
        .blocks
        .iter()
        .map(|b| (format!("{:?}", b.kind), b.tokens))
        .collect();
    assert_eq!(
        Some(blocks.values().sum::<usize>()),
        estimate.projected_request_tokens
    );
    println!(
        "P42 {}",
        json!({
            "protocol":protocol, "search":search,"profile":profile,"extended":extended,"long":long_reply,
            "projected":estimate.projected_request_tokens,"blocks":blocks,
            "tools":schemas,"count":schemas.len(),"requests":requests.len(),
            "schema_wire":HeuristicTokenizer.count(&main["tools"].to_string()),
            "title_wire":HeuristicTokenizer.count(&title_wire),
            "title_repeated":title_wire.matches("abcd").count(),
        })
    );
    for marker in [
        RULE,
        SKILL,
        QUERY,
        // The skill tool description also mentions the opening tag twice.
        "</available-skills>",
        "[DeepAgent runtime context snapshot]",
    ] {
        assert_eq!(wire.matches(marker).count(), 1, "{protocol} {marker}");
    }
    for marker in [FILE, "deepagent.workspace_structure", "PRIVATE-SKILL-BODY"] {
        assert!(!wire.contains(marker), "{protocol} {marker}");
    }
    assert!(title_wire.contains("Create a short conversation title"));
    assert!(title_wire.contains(QUERY));
    if long_reply {
        assert!(title_wire.contains("abcd"));
        assert!(
            HeuristicTokenizer.count(&title_wire) < 220,
            "{protocol} title input"
        );
    } else {
        assert!(title_wire.contains("Acknowledged."));
    }
    assert!(title["tools"].as_array().is_none_or(Vec::is_empty));
    for marker in [
        RULE,
        SKILL,
        FILE,
        "PRIVATE-SKILL-BODY",
        "[DeepAgent runtime context snapshot]",
    ] {
        assert!(!title_wire.contains(marker), "{protocol} title {marker}");
    }
    main["tools"].take()
}

// Compare all four P4.3 candidates against the same catalog, including any
// that remain eager. No extra source labels or actual candidate invocation.
async fn optional_discovery(lazy: &Value, eager: &Value) {
    use deepagent_builtins::{DeferredToolSnapshot, ToolSearchTool};
    use deepagent_tools::Tool;
    let cases = [
        ("enter_worktree", "create isolated worktree", "创建工作树"),
        ("exit_worktree", "end worktree session", "退出工作树"),
        ("session_search", "search prior sessions", "搜索历史会话"),
        ("plan_execute", "plan subtasks", "规划子任务"),
    ];
    let visible = lazy.as_array().unwrap();
    let mut catalog = vec![];
    let mut schemas = BTreeMap::new();
    for tool in eager.as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        if cases.iter().any(|case| case.0 == name) || !visible.iter().any(|v| v["name"] == name) {
            catalog.push(DeferredToolSnapshot {
                name: name.into(),
                description: tool["description"].as_str().unwrap().into(),
            });
            schemas.insert(name, &tool["parameters"]);
        }
    }
    let search =
        ToolSearchTool::with_schemas(catalog, Arc::default(), |name| schemas.get(name).copied());
    for (name, english, chinese) in cases {
        let mut hits = vec![];
        let select = format!("select:{name}");
        for query in [english, chinese, select.as_str()] {
            let output = search.invoke(json!({"query":query})).await.unwrap();
            assert!(output.ok);
            hits.push(output.value["loaded"][0] == name);
        }
        println!("P44 {name} english/chinese/select {hits:?}");
        assert_eq!(hits, [true; 3], "{name}");
    }
}

#[tokio::test]
async fn p44_chinese_search_exposes_only_the_requested_schema_on_the_next_call() {
    for (protocol, mode) in ROUTES {
        let f = Fixture::new(protocol, None).await;
        let first = AtomicBool::new(true);
        let server = http_fixture::Fixture::start_routed(move |_| {
            let events = if first.swap(false, Ordering::SeqCst) {
                tool_events(
                    mode,
                    "find-plan",
                    "tool_search",
                    json!({"query":"规划子任务"}),
                )
            } else {
                text_events(mode)
            };
            http_fixture::Reply::sse(sse_protocol_fixture::encode(events))
        })
        .await;
        let mut route = provider(protocol);
        route.model_url = format!("{}/v1", server.url);
        f.db.save_harness_provider(&route).unwrap();
        f.settings
            .set_tool_search_mode(ToolSearchMode::Enabled)
            .unwrap();
        let chat = ChatService::new(
            f.db.clone(),
            f.settings.clone(),
            Arc::new(Loopback),
            f.root.path(),
        );
        let session = chat.create_session(None).unwrap();
        let mut options = selection("alpha", MODEL);
        options.permission_profile = Some("developer".into());
        let run = chat
            .admit_prepared_input("plan-discovery", &session, QUERY, options)
            .unwrap();
        chat.run_prepared(
            run,
            QUERY,
            |_| {},
            |_| panic!("search must not run the plan"),
        )
        .await
        .unwrap();
        let requests = server.requests();
        assert_eq!(requests.len(), 2, "{protocol}");
        let before: Value = serde_json::from_slice(&requests[0].body).unwrap();
        let after: Value = serde_json::from_slice(&requests[1].body).unwrap();
        let initial = tools(&before);
        for name in [
            "tool_search",
            "task",
            "session_search",
            "enter_worktree",
            "exit_worktree",
        ] {
            assert!(initial.contains_key(name), "{protocol} {name}");
        }
        assert!(!initial.contains_key("plan_execute"), "{protocol}");
        let mut next = tools(&after);
        assert!(next.remove("plan_execute").is_some(), "{protocol}");
        assert_eq!(initial, next, "{protocol}");
    }
}

#[tokio::test]
async fn p42_first_input_isolation() {
    for (protocol, mode) in ROUTES {
        measure(
            protocol,
            mode,
            ToolSearchMode::Auto,
            true,
            "developer",
            false,
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "explicit three-protocol first-input audit on loopback"]
async fn p42_first_input_matrix() {
    use ToolSearchMode::{Auto, Disabled, Enabled};
    for (protocol, mode) in ROUTES {
        let auto = measure(protocol, mode, Auto, true, "developer", false).await;
        let lazy = measure(protocol, mode, Enabled, true, "developer", false).await;
        let eager = measure(protocol, mode, Disabled, true, "developer", false).await;
        let has_search = |v: &Value| {
            v.as_array()
                .unwrap()
                .iter()
                .any(|tool| tool.get("function").unwrap_or(tool)["name"] == "tool_search")
        };
        assert!(has_search(&lazy));
        assert!(!has_search(&eager));
        assert!(lazy.as_array().unwrap().len() < eager.as_array().unwrap().len());
        assert!(auto == lazy || auto == eager);
        if mode == WireMode::Responses {
            optional_discovery(&lazy, &eager).await;
        }
        for search in [Auto, Enabled] {
            measure(protocol, mode, search, false, "developer", false).await;
        }
        measure(protocol, mode, Auto, true, "read_only", false).await;
        measure(protocol, mode, Auto, true, "developer", true).await;
    }
}
