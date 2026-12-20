use super::*;
use crate::transport::{EventSink, TransportRequest};
use deepagent_core::error::CoreError;
use std::sync::Mutex;

#[derive(Default)]
struct Capture(Arc<Mutex<Vec<serde_json::Value>>>);

#[async_trait::async_trait]
impl HttpTransport for Capture {
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        let requests = self.0.clone();
        crate::test_sdk::runtime(vec![], move |request| {
            requests
                .lock()
                .unwrap()
                .push(crate::test_sdk::body(request))
        })
    }

    async fn stream(&self, request: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        Err(CoreError::other("synthetic stop after capturing wire"))
    }
}

#[tokio::test]
async fn p2_sdk_projection_and_budget_match_dispatched_tools() {
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        let capture = Arc::new(Capture::default());
        let mut config = ModelConfig::deepseek("fixture").with_wire_mode(mode);
        config.defaults.max_output_tokens = Some(512);
        let mut capability = config.capability("fixture");
        capability.tool_protocol = Some(crate::ToolProtocol {
            native_search: true,
            namespaces: true,
            max_description_chars: Some(8),
            ..Default::default()
        });
        config.capabilities.push(capability);
        let request = ResponseRequest::new(
            "fixture",
            vec![deepagent_core::message::Message::user("demo")],
        )
        .with_tools(
            ["tool_search", "mcp__docs__get", "mcp__docs__find"]
                .map(|name| {
                    crate::ToolSchema::function(
                        name,
                        "synthetic description",
                        serde_json::json!({"type":"object"}),
                    )
                })
                .to_vec(),
        );
        let client = ModelClient::new(capture.clone(), config.clone());
        let expected = client.project_request_tools(&request).unwrap().1;
        // The fixture sends an empty stream after capturing the SDK request.
        let result = client.stream_response(request.clone()).await;
        {
            let requests = capture.0.lock().unwrap();
            assert_eq!(requests.len(), 1, "{mode:?} {:?}", result.err());
            assert_eq!(requests[0]["tools"], serde_json::json!(expected.tools));
        }
        config.capabilities[0]
            .tool_protocol
            .as_mut()
            .unwrap()
            .max_total_bytes = Some(1);
        let client = ModelClient::new(capture.clone(), config);
        let err = client.stream_response(request).await.unwrap_err();
        assert!(
            err.to_string().contains("max_total_bytes"),
            "{mode:?} {err}"
        );
        assert_eq!(capture.0.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn portable_tool_errors_identify_the_wire_path_before_transport() {
    for (mode, path) in [
        (WireMode::Responses, "parameters"),
        (WireMode::ChatCompletions, "function.parameters"),
        (WireMode::Messages, "input_schema"),
    ] {
        let capture = Arc::new(Capture::default());
        let client = ModelClient::new(
            capture.clone(),
            ModelConfig::deepseek("fixture").with_wire_mode(mode),
        );
        let request = ResponseRequest::new(
            "fixture",
            vec![deepagent_core::message::Message::user("demo")],
        )
        .with_tools(vec![crate::ToolSchema::function(
            "lookup",
            "private description",
            serde_json::json!({"type":"object","oneOf":[{"required":["x"]},{"required":["y"]}]}),
        )]);
        let projected = client
            .project_request_tools(&request)
            .err()
            .expect("preflight");
        let sent = crate::protocol::codec_for(mode)
            .encode_body(&client, request.with_max_output_tokens(512))
            .unwrap_err();
        for err in [projected, sent] {
            let detail = err.to_string();
            for expected in [
                crate::protocol::codec_for(mode).name(),
                "lookup",
                path,
                "oneOf",
            ] {
                assert!(detail.contains(expected), "{detail}");
            }
            assert!(!detail.contains("private description"));
        }
        assert!(capture.0.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn h219_tool_projection_matches_actual_adapter_for_both_protocols_and_defaults() {
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        for cancelled in [false, true] {
            for empty in [false, true] {
                let transport = Arc::new(Capture::default());
                let client = ModelClient::new(
                    transport.clone(),
                    ModelConfig::deepseek("synthetic-placeholder")
                        .with_wire_mode(mode)
                        .with_defaults(ResponseDefaults::default()),
                );
                let tools = if empty {
                    Vec::new()
                } else {
                    ["read_file", "apply_patch", "web_search"]
                        .map(|name| {
                            crate::ToolSchema::function(
                                name,
                                "private description",
                                serde_json::json!({"type":"object"}),
                            )
                        })
                        .to_vec()
                };
                let projection = client
                    .project_tool_schemas("deepseek-v4-pro", &tools)
                    .unwrap();
                assert!(transport.0.lock().unwrap().is_empty());
                let request = ResponseRequest::new(
                    "deepseek-v4-pro",
                    vec![deepagent_core::message::Message::user("private prompt")],
                )
                .with_tools(tools.clone());
                let result = if cancelled {
                    client
                        .stream_response_cancelled(request, Arc::new(AtomicBool::new(false)))
                        .await
                } else {
                    client.stream_response(request).await
                };
                assert!(result.is_err());
                let requests = transport.0.lock().unwrap();
                assert_eq!(requests.len(), 1);
                let wire = requests[0]
                    .get("tools")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!([]));
                assert_eq!(serde_json::json!(projection.tools), wire);
                assert_eq!(projection.model, requests[0]["model"]);
                assert_eq!(projection.wire_mode, mode);
                assert!(
                    tools.iter().all(|tool| tool.kind == "function"),
                    "projection must not mutate the host schema"
                );
                if !empty {
                    if mode == WireMode::Responses {
                        assert_eq!(wire[1]["type"], "function");
                        assert_eq!(wire[1]["parameters"], tools[1].function.parameters);
                        assert_eq!(wire[2]["type"], "function");
                    } else {
                        assert!(wire
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|tool| tool["type"] == "function"
                                && tool["function"]["parameters"].is_object()));
                    }
                }
            }
        }
    }
}
