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
) -> BTreeMap<String, [usize; 2]> {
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
    let main: Value = serde_json::from_slice(&requests[0].body).unwrap();
    let title: Value = serde_json::from_slice(&requests[1].body).unwrap();
    let wire = main.to_string();
    let schemas = tools(&main);
    assert!(schemas.contains_key("skill_search"));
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
    schemas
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
        assert!(lazy.contains_key("tool_search"));
        assert!(!eager.contains_key("tool_search"));
        assert!(lazy.len() < eager.len());
        assert!(auto == lazy || auto == eager);
        for search in [Auto, Enabled] {
            measure(protocol, mode, search, false, "developer", false).await;
        }
        measure(protocol, mode, Auto, true, "read_only", false).await;
        measure(protocol, mode, Auto, true, "developer", true).await;
    }
}
