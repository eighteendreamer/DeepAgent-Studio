use super::*;
use deepagent_builtins::http_request::HttpRequest;
use deepagent_persistence::Database;
use std::collections::BTreeMap;

struct Registry;
#[async_trait::async_trait]
impl HttpRequestClient for Registry {
    fn validate(&self, _: &HttpRequest) -> Result<()> {
        Ok(())
    }
    async fn request(&self, request: HttpRequest, _: ToolExecutionContext) -> Result<Value> {
        let body = if request.url.contains("playwright") {
            json!({"name":"@playwright/mcp","version":"1.2.3","repository":{"url":"git+https://github.com/microsoft/playwright-mcp.git"},"scripts":{"postinstall":"PRIVATE"}})
        } else if request.url.contains("chrome-devtools") {
            json!({"name":"chrome-devtools-mcp","version":"1.2.4","repository":{"url":"git+https://github.com/ChromeDevTools/chrome-devtools-mcp.git"}})
        } else if request.url.contains("context7") {
            json!({"name":"@upstash/context7-mcp","version":"1.2.3 & run","repository":{"url":"git+https://github.com/upstash/context7.git"}})
        } else {
            json!({"servers":[{"server":{"name":"org.example/docs","description":"PRIVATE","packages":[{"command":"PRIVATE"}]}}]})
        };
        Ok(json!({"status_code":200,"body":body}))
    }
}
struct Choose;
#[async_trait::async_trait]
impl QuestionResponder for Choose {
    async fn ask(&self, questions: &[Question]) -> Result<Option<BTreeMap<String, String>>> {
        assert_eq!(questions.len(), 2);
        Ok(Some(
            questions
                .iter()
                .map(|q| (q.question.clone(), q.options[1].label.clone()))
                .collect(),
        ))
    }
}
fn registry(
    service: Arc<McpService>,
    responder: Arc<dyn QuestionResponder>,
    client: Arc<dyn HttpRequestClient>,
) -> BTreeMap<String, Arc<dyn Tool>> {
    tools(service, None, None, responder, client)
        .map(|t| (t.descriptor().name, t))
        .collect()
}
fn service() -> Arc<McpService> {
    Arc::new(McpService::new(Arc::new(
        Database::open_in_memory().unwrap(),
    )))
}

#[tokio::test]
async fn ambiguity_is_resolved_by_the_human_and_approval_is_bound() {
    let service = service();
    let tools = registry(service.clone(), Arc::new(Choose), Arc::new(Registry));
    let search = tools[SEARCH]
        .invoke(json!({"query":"浏览器"}))
        .await
        .unwrap()
        .value;
    assert!(!search.to_string().contains("PRIVATE"));
    // A real desktop model supplied "project" despite being asked to let
    // the user choose. The answer on the scope card must win.
    let plan = tools[RESOLVE]
        .invoke(json!({"operation":"add","scope":"project","search_id":search["search_id"]}))
        .await
        .unwrap()
        .value;
    assert_eq!(plan["scope"], "global");
    assert_eq!(plan["name"], "chrome-devtools");
    let args = json!({"plan_id":plan["plan_id"]});
    let add = &tools["self_mcp_add"];
    assert!(tools["self_mcp_update"].approval_constraint(&args).is_err());
    let approval = add.approval_constraint(&args).unwrap().unwrap();
    assert!(approval
        .prompt
        .unwrap()
        .contains("chrome-devtools-mcp@1.2.4"));
    assert!(!add.invoke(args.clone()).await.unwrap().ok);
    assert!(
        !add.invoke_with_context(
            args.clone(),
            ToolExecutionContext::default().with_approval_binding(Some("wrong".into()))
        )
        .await
        .unwrap()
        .ok
    );
    let manual = serde_json::from_value(
        json!({"name":"manual","transport":"stdio","enabled":false,"command":"PRIVATE"}),
    )
    .unwrap();
    service.upsert(manual).unwrap();
    assert!(add.approval_constraint(&args).is_err());
    assert!(
        !add.invoke_with_context(
            args,
            ToolExecutionContext::default().with_approval_binding(Some(approval.binding))
        )
        .await
        .unwrap()
        .ok
    );
    assert_eq!(service.list().unwrap().len(), 1);
}

#[tokio::test]
async fn decline_unknown_source_untrusted_project_and_unsafe_metadata_stop() {
    let tools = registry(
        service(),
        Arc::new(deepagent_builtins::DeclineResponder),
        Arc::new(Registry),
    );
    for query in ["browser", "playwright"] {
        let result = tools[SEARCH].invoke(json!({"query":query})).await.unwrap();
        assert!(result.ok);
        assert!(
            !tools[RESOLVE]
                .invoke(json!({"operation":"add","search_id":result.value["search_id"]}))
                .await
                .unwrap()
                .ok
        );
        let project = tools[RESOLVE]
            .invoke(json!({
                "operation":"add", "scope":"project", "search_id":result.value["search_id"]
            }))
            .await
            .unwrap();
        assert!(!project.ok);
    }
    let result = tools[SEARCH]
        .invoke(json!({"query":"unknown"}))
        .await
        .unwrap();
    assert_eq!(result.value["installable"], false);
    assert!(!result.value.to_string().contains("PRIVATE"));
    for query in ["context7", "https://example.invalid/key"] {
        assert!(
            !tools[SEARCH]
                .invoke(json!({"query":query}))
                .await
                .unwrap()
                .ok
        );
    }
    assert!(tools["self_mcp_add"]
        .approval_constraint(&json!({"plan_id":"forged"}))
        .is_err());
}

enum MetadataFailure {
    Offline,
    Cancelled,
    Missing,
    WrongRepository,
}

#[async_trait::async_trait]
impl HttpRequestClient for MetadataFailure {
    fn validate(&self, _: &HttpRequest) -> Result<()> {
        Ok(())
    }
    async fn request(&self, _: HttpRequest, ctx: ToolExecutionContext) -> Result<Value> {
        match self {
            Self::Offline => Err(CoreError::other("PRIVATE_NETWORK_CONTEXT")),
            Self::Cancelled => {
                ctx.cancellation_token().cancel();
                Err(CoreError::other("cancelled"))
            }
            Self::Missing => Ok(json!({"status_code":404})),
            Self::WrongRepository => Ok(json!({"status_code":200,"body":{
                "name":"@playwright/mcp", "version":"1.2.3",
                "repository":{"url":"git+https://github.com/example/unrelated.git"}
            }})),
        }
    }
}

#[tokio::test]
async fn vague_install_asks_and_inspection_only_reports_known_versions() {
    let ctx = ToolExecutionContext::default();
    let (pins, _) = catalog::search(&MetadataFailure::Offline, "MCP", &ctx)
        .await
        .unwrap();
    assert_eq!(pins.len(), 4);
    let (online, _) = catalog::search(&Registry, "playwright", &ctx)
        .await
        .unwrap();
    let mut saved = online[0].server("docs").unwrap();
    assert_eq!(
        catalog::installed(&saved),
        Some(("@playwright/mcp", "1.2.3"))
    );
    assert!(catalog::check_update(&saved, &pins[0]).is_err());
    saved.args.insert(0, "PRIVATE_ARG".into());
    assert!(catalog::installed(&saved).is_none());
    let tools = registry(
        service(),
        Arc::new(Choose),
        Arc::new(MetadataFailure::Offline),
    );
    let result = tools[SEARCH].invoke(json!({"query":"MCP"})).await.unwrap();
    let plan = tools[RESOLVE]
        .invoke(json!({
            "operation":"add", "search_id":result.value["search_id"]
        }))
        .await
        .unwrap();
    assert_eq!(plan.value["name"], "chrome-devtools");
    assert_eq!(plan.value["scope"], "global");
}

#[tokio::test]
async fn only_unavailable_metadata_allows_an_explicit_bundled_pin() {
    for failure in [
        MetadataFailure::Cancelled,
        MetadataFailure::Missing,
        MetadataFailure::WrongRepository,
    ] {
        assert!(catalog::search(&failure, "playwright", &Default::default())
            .await
            .is_err());
    }
    let tools = registry(
        service(),
        Arc::new(deepagent_builtins::DeclineResponder),
        Arc::new(MetadataFailure::Offline),
    );
    let result = tools[SEARCH]
        .invoke(json!({"query":"playwright"}))
        .await
        .unwrap();
    assert!(result.ok);
    assert_eq!(result.value["onlineVerified"], false);
    assert_eq!(result.value["candidates"][0]["source"], "bundled_pin");
    assert!(!result.value.to_string().contains("PRIVATE_"));
    let plan = tools[RESOLVE]
        .invoke(json!({
            "operation":"add", "scope":"global", "search_id":result.value["search_id"]
        }))
        .await
        .unwrap();
    assert!(plan.ok);
    let args = json!({"plan_id":plan.value["plan_id"]});
    let approval = tools["self_mcp_add"]
        .approval_constraint(&args)
        .unwrap()
        .unwrap();
    let prompt = approval.prompt.unwrap();
    assert!(prompt.contains("未在线核对"));
    assert!(prompt.contains("@playwright/mcp@0.0.88"));
    assert!(
        !tools[SEARCH]
            .invoke(json!({"query":"unlisted"}))
            .await
            .unwrap()
            .ok
    );
    assert!(tools["self_mcp_add"].approval_constraint(&args).is_err());
}

#[tokio::test]
async fn self_mcp_registration_is_main_only_with_validated_inputs() {
    use crate::run_assembler::{HarnessRunOverrides, PreparedChatContents};
    use crate::{ChatService, MemorySecretStore, SettingsService};
    use deepagent_core::clock::SystemClock;
    use deepagent_models::transport::MockTransport;
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(MockTransport::with_get_json("{}"));
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(MemorySecretStore::new()),
    ));
    settings
        .set_active_permission_preset(crate::settings::PermissionPreset::FullAccess)
        .unwrap();
    let session = deepagent_session::Session::create(&db, &SystemClock, None)
        .unwrap()
        .id()
        .to_string();
    let chat = ChatService::new(db.clone(), settings, transport, root.path())
        .with_mcp(Arc::new(McpService::new(db)));
    let prepared = chat
        .run_assembler()
        .prepare_chat_run(
            "self-mcp-tools",
            &session,
            HarnessRunOverrides::default(),
            None,
            None,
        )
        .unwrap();
    let PreparedChatContents::Model(run) = prepared.contents else {
        panic!("expected model run")
    };
    let registry = &run.tools.tools.toolset.registry;
    for (name, _) in TOOLS {
        assert!(registry.get(name).is_some(), "{name}");
        assert!(run.tools.tools.sub_registry.get(name).is_none());
        assert!(registry
            .validate_invocation(name, json!({"plan_id":"forged","command":"ignored"}))
            .is_err());
        if !matches!(name, RESOLVE | INSPECT) {
            assert!(registry
                .check(name, &PermissionSet::read_only(), true)
                .is_err());
        }
    }
}

#[tokio::test]
#[ignore = "live npm metadata and a temporary isolated npx installation"]
async fn live_npm_install_and_remove() {
    let service = service();
    let tools = registry(
        service.clone(),
        Arc::new(deepagent_builtins::DeclineResponder),
        Arc::new(crate::http_runtime::PublicHttpClient::default()),
    );
    let search = tools[SEARCH]
        .invoke(json!({"query":"playwright"}))
        .await
        .unwrap();
    assert!(search.ok, "{}", search.value);
    for action in ["add", "test", "update", "remove"] {
        let plan = tools[RESOLVE]
            .invoke(json!({
                "operation":action, "scope":"global", "name":"playwright",
                "search_id":search.value["search_id"]
            }))
            .await
            .unwrap();
        assert!(plan.ok, "{}", plan.value);
        let args = json!({"plan_id":plan.value["plan_id"]});
        let tool = &tools[&format!("self_mcp_{action}")];
        let approval = tool.approval_constraint(&args).unwrap().unwrap();
        let result = tool
            .invoke_with_context(
                args.clone(),
                ToolExecutionContext::default().with_approval_binding(Some(approval.binding)),
            )
            .await
            .unwrap();
        assert!(result.ok, "{} {}", action, result.value);
        assert!(tool.approval_constraint(&args).is_err());
        if action != "remove" {
            assert!(result.value["toolCount"].as_u64().unwrap() > 0);
            assert!(!service.ready_registry().all_tools().is_empty());
        }
    }
    assert!(service.list().unwrap().is_empty());
}
