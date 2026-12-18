//! Native discovery compatibility, distinct from the existing function tool.
//! Item vocabulary follows the inspected Codex protocol reference; this is not
//! a claim that DeepSeek's undocumented native request declaration is enabled.
use super::*;
use crate::ResponseItem;
use deepagent_core::message::Message;
use serde_json::{json, Value};

fn declared(mode: WireMode, policy: Value) -> ModelClient {
    let mut config = ModelConfig::deepseek("fixture").with_wire_mode(mode);
    let mut cap = serde_json::to_value(config.capability("fixture")).unwrap();
    cap["tool_protocol"] = policy;
    config.capabilities = vec![serde_json::from_value(cap).unwrap()];
    ModelClient::new(Arc::new(crate::MockTransport::default()), config)
}

fn function(name: &str) -> crate::ToolSchema {
    crate::ToolSchema::function(name, "lookup", json!({"type":"object","properties":{}}))
}

#[test]
fn p2_protocol_is_model_scoped_and_groups_only_declared_responses_routes() {
    let policy = json!({"native_search":true,"namespaces":true});
    let tools = vec![
        function("tool_search"),
        function("mcp__docs__find"),
        function("mcp__mail__find"),
    ];
    let client = declared(WireMode::Responses, policy.clone());
    let wire = client
        .project_tool_schemas("fixture", &tools)
        .unwrap()
        .tools;
    assert_eq!(wire[0]["type"], "tool_search");
    assert_eq!(wire[0]["execution"], "client");
    assert_eq!(wire[1]["type"], "namespace");
    assert_eq!(wire[1]["name"], "mcp__docs");
    assert_eq!(wire[1]["tools"][0]["name"], "find");
    assert_eq!(wire[2]["name"], "mcp__mail");
    assert_eq!(
        client.project_tool_schemas("other", &tools).unwrap().tools[0]["type"],
        "function"
    );
    for mode in [WireMode::ChatCompletions, WireMode::Messages] {
        let client = declared(mode, policy.clone());
        let wire = client.project_tool_schemas("fixture", &tools).unwrap();
        assert_eq!(wire.tool_name(&wire.tools[1]), Some("mcp__docs__find"));
    }
}

fn call(execution: &str, call_id: Value) -> Value {
    json!({"type":"tool_search_call", "id":"tsc-h152", "call_id":call_id,
        "execution":execution, "status":"completed",
        "arguments":{"query":"calendar create", "max_results":1}})
}

fn search_history() -> ResponseRequest {
    let input = serde_json::from_value(json!([
        {"type":"message","role":"user","content":"fixture"},
        call("client",json!("lookup")),
        {"type":"tool_search_output","execution":"client","call_id":"lookup","status":"completed",
            "tools":[{"type":"function","name":"mcp__docs__find","description":"old",
                "parameters":{"type":"object","properties":{}}}]},
        {"type":"function_call","call_id":"f1","name":"mcp__docs__find","arguments":"{}"},
        {"type":"function_call_output","call_id":"f1","output":"ok"}
    ]))
    .unwrap();
    ResponseRequest::from_response_items("fixture", None, input)
        .with_tools(vec![function("tool_search"), function("mcp__docs__find")])
}

#[test]
fn p2_native_history_has_one_definition_and_a_stable_tool_prefix() {
    let client = declared(
        WireMode::Responses,
        json!({"native_search":true,"namespaces":true}),
    );
    let first = ResponseRequest::new("fixture", vec![Message::user("fixture")])
        .with_tools(vec![function("tool_search")]);
    let history = search_history();
    let wire = serde_json::to_value(client.prepare_response_request(history.clone())).unwrap();
    let (source, projection) = client.project_request_tools(&history).unwrap();
    assert_eq!(wire["tools"], json!(projection.tools));
    assert_eq!(source.len(), 1);
    assert_eq!(wire["tools"].as_array().unwrap().len(), 1);
    assert_eq!(wire["input"][2]["tools"][0]["type"], "namespace");
    assert_eq!(
        wire["input"][2]["tools"][0]["tools"][0]["defer_loading"],
        true
    );
    assert_eq!(wire["input"][3]["namespace"], "mcp__docs");
    assert_eq!(wire["input"][3]["name"], "find");
    assert_eq!(
        client
            .cache_prefix_diagnostics(&first, None)
            .unwrap()
            .tool_schema_hash,
        client
            .cache_prefix_diagnostics(&history, None)
            .unwrap()
            .tool_schema_hash
    );
    let mut removed = history.clone();
    removed.tools.pop();
    let wire = serde_json::to_value(client.prepare_response_request(removed)).unwrap();
    assert_eq!(wire["input"][2]["tools"], json!([]));
    for mode in [
        WireMode::Responses,
        WireMode::Messages,
        WireMode::ChatCompletions,
    ] {
        let plain = declared(mode, json!({}));
        let prepared = plain.prepare_response_request(history.clone());
        assert!(
            matches!(&prepared.input[1],ResponseItem::FunctionCall {name,call_id,..} if name=="tool_search" && call_id=="lookup")
        );
        assert!(
            matches!(&prepared.input[2],ResponseItem::FunctionCallOutput{call_id,..} if call_id=="lookup")
        );
    }
}

#[test]
fn p2_chat_wire_keeps_search_and_loaded_function_pairs_in_order() {
    let client = declared(
        WireMode::ChatCompletions,
        json!({"native_search":true,"namespaces":true}),
    );
    let body = crate::protocol::codec_for(WireMode::ChatCompletions)
        .encode_body(&client, search_history())
        .unwrap();
    let wire: Value = serde_json::from_str(&body).unwrap();
    let messages = &wire["messages"];
    for (index, id, name) in [(1, "lookup", "tool_search"), (3, "f1", "mcp__docs__find")] {
        let call = &messages[index]["tool_calls"][0];
        assert_eq!(call["id"], id);
        assert_eq!(call["function"]["name"], name);
        assert_eq!(messages[index + 1]["tool_call_id"], id);
    }
}

#[test]
fn p2_limits_use_projected_bytes_and_never_clip_parameter_constraints() {
    for mode in [
        WireMode::Responses,
        WireMode::Messages,
        WireMode::ChatCompletions,
    ] {
        let mut tool = function("lookup");
        tool.function.description = "查找文件".into();
        let tools = [tool];
        let wire = declared(mode, json!({"max_description_chars":2}))
            .project_tool_schemas("fixture", &tools)
            .unwrap();
        let bytes = serde_json::to_vec(&wire.tools).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("查找") && !text.contains("文件") && text.contains("properties"));
        assert!(declared(
            mode,
            json!({"max_description_chars":2,"max_total_bytes":bytes.len()})
        )
        .project_tool_schemas("fixture", &tools)
        .is_ok());
        assert!(declared(
            mode,
            json!({"max_description_chars":2,"max_total_bytes":bytes.len()-1})
        )
        .project_tool_schemas("fixture", &tools)
        .is_err());
        assert!(declared(mode, json!({"max_schema_bytes":1}))
            .project_tool_schemas("fixture", &tools)
            .is_err());
    }
    let mut forced = search_history();
    forced.tool_choice = Some(json!({"type":"function","name":"mcp__docs__find"}));
    let client = declared(
        WireMode::Responses,
        json!({"namespaces":true,"native_search":true}),
    );
    let body = serde_json::to_value(client.prepare_response_request(forced)).unwrap();
    assert_eq!(body["tools"][1]["name"], "mcp__docs__find");
    let client = declared(
        WireMode::Responses,
        json!({"native_search":true,"max_total_bytes":230}),
    );
    assert!(client.project_request_tools(&search_history()).is_err());
    assert!(client
        .cache_prefix_diagnostics(&search_history(), None)
        .is_err());
    assert!(serde_json::to_value(client.prepare_response_request(search_history())).is_err());
}

#[test]
fn p2_disabled_tools_and_ambiguous_aliases_do_not_leak_definitions() {
    let client = declared(
        WireMode::Responses,
        json!({"namespaces":true,"native_search":true}),
    );
    for name in [
        "mcp__alias_v1__encoded",
        "mcp__a___b",
        "mcp___a__b",
        "mcp__a__b__c",
    ] {
        let wire = client
            .project_tool_schemas("fixture", &[function(name)])
            .unwrap();
        assert_eq!(wire.tools[0]["name"], name);
        assert_eq!(wire.tools[0]["type"], "function");
    }
    let mut config = client.config().clone();
    config.capabilities[0].supports_tools = false;
    let disabled = ModelClient::new(Arc::new(crate::MockTransport::default()), config);
    let wire = serde_json::to_value(disabled.prepare_response_request(search_history())).unwrap();
    assert!(wire.get("tools").is_none());
    assert_eq!(wire["input"][1]["type"], "function_call");
    assert_eq!(wire["input"][2]["type"], "function_call_output");
    assert!(!wire["input"][2]["output"]
        .as_str()
        .unwrap()
        .contains("mcp__docs"));
    assert!(wire["input"][3].get("namespace").is_none());
}

#[tokio::test]
async fn p2_stream_resolves_only_advertised_namespace_members() {
    for (ns, allowed) in [("mcp__mail", true), ("mcp__other", false)] {
        let item = json!({"type":"function_call","id":"fc-p2","call_id":"call-p2","namespace":ns,
            "name":"find","arguments":"{}","status":"completed"});
        let events = vec![
            json!({"type":"response.output_item.done","output_index":0,"item":item}).to_string(),
            json!({"type":"response.completed","response":{"id":"r","object":"response","created_at":1,
                "model":"fixture","status":"completed","output":[item]}}).to_string()];
        let config = declared(WireMode::Responses, json!({"namespaces":true}))
            .config()
            .clone();
        let client = ModelClient::new(Arc::new(crate::test_sequence::mock(events)), config);
        let result = client
            .stream_response(
                ResponseRequest::new("fixture", vec![Message::user("demo")]).with_tools(vec![
                    function("mcp__docs__find"),
                    function("mcp__mail__find"),
                ]),
            )
            .await;
        if allowed {
            assert_eq!(
                result.unwrap().tool_invocations_from_items()[0].1,
                "mcp__mail__find"
            );
        } else {
            assert!(result.is_err());
        }
    }
}

async fn response(items: Vec<Value>, added: bool) -> Result<crate::Response> {
    let mut events = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if added {
            let mut start = item.clone();
            start["status"] = json!("in_progress");
            events.push(
                json!({"type":"response.output_item.added",
                "output_index":index, "item":start})
                .to_string(),
            );
        }
        events.push(
            json!({"type":"response.output_item.done",
            "output_index":index, "item":item})
            .to_string(),
        );
    }
    events.push(
        json!({"type":"response.completed", "response":{
            "id":"h152-response", "object":"response", "created_at":1,
            "model":"deepseek-flash", "status":"completed", "output":items,
            "usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}
        }})
        .to_string(),
    );
    ModelClient::new(
        Arc::new(crate::test_sequence::mock(events)),
        ModelConfig::deepseek("synthetic-h152"),
    )
    .stream_response(ResponseRequest::new(
        "deepseek-flash",
        vec![Message::user("Discover one tool")],
    ))
    .await
}

#[tokio::test]
async fn client_native_call_is_preserved_once_and_uses_existing_tool_search_invocation() {
    let item = call("client", json!("h152-call"));
    let result = response(vec![item.clone()], true).await.unwrap();
    assert_eq!(
        serde_json::to_value(&result.output_items).unwrap(),
        json!([item])
    );
    assert_eq!(
        result.tool_invocations_from_items(),
        vec![(
            "h152-call".into(),
            "tool_search".into(),
            json!({"query":"calendar create", "max_results":1}),
        )]
    );
}

#[tokio::test]
async fn server_native_call_and_catalog_are_preserved_without_client_redispatch() {
    let items = vec![
        call("server", Value::Null),
        json!({
            "type":"tool_search_output", "id":"tso-h152", "call_id":null,
            "execution":"server", "status":"completed", "tools":[{
                "type":"function", "name":"calendar_create", "description":"Synthetic tool",
                "parameters":{"type":"object", "properties":{}}
            }]
        }),
    ];
    let result = response(items.clone(), true).await.unwrap();
    assert_eq!(
        serde_json::to_value(&result.output_items).unwrap(),
        json!(items)
    );
    assert!(result.tool_invocations_from_items().is_empty());
}

#[test]
fn native_call_and_catalog_round_trip_through_shared_surface_and_request_boundary() {
    let values = vec![
        call("client", json!("h152-call")),
        json!({
            "type":"tool_search_output", "id":"tso-h152", "call_id":"h152-call",
            "execution":"client", "status":"completed", "tools":[{
                "type":"function", "name":"calendar_create",
                "description":"Synthetic tool", "parameters":{"type":"object"}
            }]
        }),
    ];
    let items: Vec<ResponseItem> = serde_json::from_value(json!(values)).unwrap();
    assert_eq!(serde_json::to_value(&items).unwrap(), json!(values));
    let request = ResponseRequest::from_response_items("deepseek-flash", None, items);
    let wire = serde_json::to_value(request).unwrap();
    assert_eq!(wire["input"], json!(values));
}

#[test]
fn native_pairs_use_existing_repair_and_reject_ambiguous_cross_kind_identities() {
    let call: ResponseItem = serde_json::from_value(call("client", json!("search"))).unwrap();
    let repaired = crate::responses::repair_tool_call_pairs(std::slice::from_ref(&call));
    assert!(
        matches!(&repaired[1], ResponseItem::ToolSearchOutput { call_id: Some(id), status, tools, .. }
        if id == "search" && status == "failed" && tools.is_empty())
    );
    let orphan = crate::responses::repair_tool_call_pairs(&repaired[1..]);
    assert!(
        matches!(&orphan[0], ResponseItem::ToolSearchCall { call_id: Some(id), .. } if id == "search")
    );
    assert_eq!(orphan[1], repaired[1]);
    let mut interleaved = vec![
        call.clone(),
        ResponseItem::Message {
            role: "user".into(),
            content: "hook context".into(),
        },
        repaired[1].clone(),
    ];
    let ordered = crate::responses::repair_tool_call_pairs(&interleaved);
    assert_eq!(ordered[0], call);
    assert_eq!(ordered[1], repaired[1]);
    interleaved.push(call.clone());
    assert!(crate::responses::validate_tool_call_ids(&interleaved).is_err());
    for incompatible in [
        ResponseItem::FunctionCall {
            call_id: "search".into(),
            name: "tool_search".into(),
            arguments: "{}".into(),
        },
        ResponseItem::FunctionCallOutput {
            call_id: "search".into(),
            output: "wrong kind".into(),
        },
    ] {
        assert!(
            crate::responses::normalize_tool_output_kinds(&[call.clone(), incompatible]).is_err()
        );
    }
    let server = serde_json::from_value::<ResponseItem>(call_value_server()).unwrap();
    assert_eq!(
        crate::responses::repair_tool_call_pairs(std::slice::from_ref(&server)),
        [server]
    );
}

fn call_value_server() -> Value {
    call("server", Value::Null)
}

#[tokio::test]
async fn malformed_native_client_identity_never_becomes_successful_empty_output() {
    for invalid in [Value::Null, json!(""), json!(12)] {
        let result = response(vec![call("client", invalid)], false).await;
        assert!(
            result.is_err(),
            "client discovery requires a usable call identity"
        );
    }
}

#[tokio::test]
async fn incomplete_snapshot_cannot_dispatch_a_native_call_without_an_item_done() {
    for explicit_done in [false, true] {
        let item = call("client", json!("native-truncated"));
        let mut events = Vec::new();
        if explicit_done {
            events.push(
                json!({"type":"response.output_item.done", "output_index":0, "item":item})
                    .to_string(),
            );
        }
        events.push(
            json!({"type":"response.incomplete", "response":{
                "id":"h152-incomplete", "object":"response", "created_at":1,
                "model":"deepseek-flash", "status":"incomplete", "output":[item],
                "incomplete_details":{"reason":"max_output_tokens"}
            }})
            .to_string(),
        );
        let response = ModelClient::new(
            Arc::new(crate::test_sequence::mock(events)),
            ModelConfig::deepseek("synthetic-h152"),
        )
        .stream_response(ResponseRequest::new(
            "deepseek-flash",
            vec![Message::user("discover")],
        ))
        .await
        .unwrap();
        assert_eq!(
            response.tool_invocations_from_items().len(),
            usize::from(explicit_done),
            "only an explicit completed item may dispatch after a truncated terminal"
        );
    }
}

#[tokio::test]
async fn ordinary_function_tool_search_keeps_its_original_protocol_kind() {
    let item = json!({"type":"function_call", "id":"fc-h152", "call_id":"h152-function",
        "name":"tool_search", "arguments":"{\"query\":\"calendar\",\"max_results\":1}"});
    let result = response(vec![item], true).await.unwrap();
    assert_eq!(
        serde_json::to_value(&result.output_items).unwrap()[0]["type"],
        "function_call"
    );
    assert_eq!(result.tool_invocations_from_items()[0].1, "tool_search");
}
