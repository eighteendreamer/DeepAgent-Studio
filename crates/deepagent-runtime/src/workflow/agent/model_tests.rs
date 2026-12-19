use super::*;
use crate::test_http::{protocol, Fixture};
use deepagent_models::{ModelConfig, WireMode};
use std::time::Duration;

fn workflow() -> WorkflowAgent {
    let definition = serde_json::from_value(json!({
        "version":1, "nodes":[
            {"id":"start","kind":"start"},
            {"id":"llm","kind":"llm","config":{"llmPrompt":"request"}},
            {"id":"end","kind":"end"}
        ],"edges":[{"id":"a","source":"start","target":"llm"},{"id":"b","source":"llm","target":"end"}]
    })).unwrap();
    WorkflowAgent::new(
        crate::workflow::compile(definition).unwrap(),
        Map::new(),
        None,
        NodeEventPublisher::default(),
    )
    .unwrap()
}

#[tokio::test]
async fn p7_workflow_respects_the_selected_protocol_and_accounts_once() {
    for mode in [
        WireMode::Responses,
        WireMode::Messages,
        WireMode::ChatCompletions,
    ] {
        let mut events = protocol::start(mode);
        events.push(protocol::delta(mode, "answer", 1));
        events.extend(protocol::finish(mode, "answer", 2));
        let reply = protocol::encode(events);
        let server = Fixture::start_for_endpoint(
            Some(mode),
            move |_| (200, vec![(Duration::ZERO, reply.clone())]),
            Duration::ZERO,
            vec![],
        )
        .await;
        let client = ModelClient::new(
            Arc::new(Fixture::transport()),
            ModelConfig::new(&server.base_url, "synthetic", mode),
        );
        let mut agent = workflow().with_model(Arc::new(client), "shared-model".into());
        let config = serde_json::from_value(json!({
            "llmPrompt":"portable-prompt", "llmSystemPrompt":"portable-rules", "llmMaxTokens": 24, "maxTokens": 12,
            "upstreamTexts":[{"text":"upstream-value"}]
        })).unwrap();
        let response = agent.execute_llm("llm", &config).await;
        let requests = server.finish().await;
        assert_eq!(requests.len(), 1, "{mode:?}");
        let body = &requests[0];
        assert_eq!(body["model"], "shared-model");
        assert_eq!(body["stream"], true);
        let (input, output) = match mode {
            WireMode::Responses => ("input", "max_output_tokens"),
            WireMode::Messages => ("messages", "max_tokens"),
            WireMode::ChatCompletions => ("messages", "max_completion_tokens"),
        };
        assert!(
            body[input].to_string().contains("portable-prompt"),
            "{mode:?}"
        );
        assert!(
            body[input].to_string().contains("upstream-value"),
            "{mode:?}"
        );
        assert!(body.to_string().contains("portable-rules"));
        assert_eq!(body[output], 24, "{mode:?}");
        assert_eq!(response.unwrap()["text"], "answer");
        let usage = agent.model_usage();
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0].model_id, "shared-model");
        assert!(usage[0].usage_complete);
        assert_eq!(agent.usage.take_raw().len(), 1);
    }
}

#[tokio::test]
async fn p7_invalid_budget_and_cancellation_do_not_start_a_workflow_call() {
    let server = Fixture::start(Vec::new()).await;
    let client = ModelClient::new(
        Arc::new(Fixture::transport()),
        ModelConfig::new(&server.base_url, "synthetic", WireMode::Responses),
    );
    let mut agent = workflow().with_model(Arc::new(client), "shared-model".into());
    for key in ["llmMaxTokens", "maxTokens"] {
        let config = Map::from_iter([(key.to_owned(), json!(u64::from(u32::MAX) + 1))]);
        let error = agent.execute_llm("llm", &config).await.unwrap_err();
        assert!(error.to_string().contains("supported range"));
    }
    let mut agent = agent.with_cancel(Arc::new(AtomicBool::new(true)));
    let error = agent.execute_llm("llm", &Map::new()).await.unwrap_err();
    assert!(error.to_string().contains("cancelled"));
    assert!(server.finish().await.is_empty());
    assert!(agent.model_usage().is_empty());
    assert!(agent.usage.take_raw().is_empty());
}
