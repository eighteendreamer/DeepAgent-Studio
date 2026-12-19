use super::*;
use deepagent_context::meter::measure_budgeted_response_request;
use deepagent_core::{response_item::ResponseItem, runtime_snapshot::RuntimeSnapshot};
use deepagent_models::{
    MockTransport, ModelClient, ModelConfig, ResponseRequest, ToolSchema, WireMode,
};

const MODES: [WireMode; 3] = [
    WireMode::Responses,
    WireMode::ChatCompletions,
    WireMode::Messages,
];

fn client(mode: WireMode) -> ModelClient {
    ModelClient::new(
        Arc::new(MockTransport::default()),
        ModelConfig::new("https://example.invalid", "fixture", mode),
    )
}

fn message(role: &str, text: &str) -> ResponseItem {
    ResponseItem::Message {
        role: role.into(),
        content: text.into(),
    }
}

fn request(items: &[ResponseItem], tools: &[ToolSchema]) -> ResponseRequest {
    ResponseRequest::from_response_items(
        "fixture",
        Some("Offline assistant.".into()),
        items.to_vec(),
    )
    .with_tools(tools.to_vec())
    .with_max_output_tokens(512)
}

// Exclude catalog preparation, metering and reporting from request assembly.
fn sample(
    case: &str,
    n: usize,
    items: &[ResponseItem],
    tools: &[ToolSchema],
    baseline: Option<[usize; 3]>,
) -> [usize; 3] {
    let mut totals = [0; 3];
    for (i, mode) in MODES.into_iter().enumerate() {
        let client = client(mode);
        let req = request(items, tools);
        let bytes = client.response_prompt_byte_estimate(&req).unwrap();
        assert!(bytes > 0);
        let surface = measure_budgeted_response_request(&client, &req, |_| 0);
        let mut times = [0; 21];
        for t in &mut times {
            let start = Instant::now();
            let encoded = client
                .response_prompt_byte_estimate(&request(items, tools))
                .unwrap();
            *t = start.elapsed().as_micros();
            assert_eq!(encoded, bytes);
        }
        times.sort_unstable();
        let tokens = surface.total();
        totals[i] = tokens;
        assert!(tokens > 0);
        match case {
            "Skills" => assert!(surface.skill_catalog > 0 && surface.skill_schemas > 0),
            "Host" => assert!(surface.tool_catalog > 0),
            "calls" if n > 0 => assert!(surface.tool_calls > 0 && surface.tool_outputs > 0),
            _ if case.starts_with("Mcp(") => {
                assert!(surface.mcp_instructions > 0 && surface.tool_catalog > 0)
            }
            _ => {}
        }
        let growth = baseline.map(|b| {
            assert!(tokens > b[i]);
            tokens - b[i]
        });
        println!(
            "P4 {}",
            json!({"case":case,"n":n,"wire":format!("{mode:?}"),"source":surface.source,
            "tokens":tokens,"growth":growth,
            "instructions":surface.instructions,"messages":surface.messages,"runtime":surface.dynamic_runtime,
            "skill_catalog":surface.skill_catalog,"mcp_instructions":surface.mcp_instructions,
            "tool_catalog":surface.tool_catalog,"schema":surface.tools,"visible":tools.len(),
            "calls":surface.tool_calls,"outputs":surface.tool_outputs,
            "bytes":bytes,"median_us":times[10],"p95_us":times[19]})
        );
    }
    totals
}

pub(super) fn first(
    case: &str,
    n: usize,
    sections: BTreeMap<String, Option<String>>,
    tools: &[ToolSchema],
) {
    let mut items = vec![];
    if !sections.is_empty() {
        items.push(
            RuntimeSnapshot {
                version: 2,
                series: 1,
                revision: 1,
                stable_rules_sha256: "a".repeat(64),
                context: String::new(),
            }
            .with_sections(true, sections)
            .to_item(),
        );
    }
    items.push(message("user", "你好"));
    sample(case, n, &items, tools, None);
}

pub(super) fn history(checkpoints: &[usize], calls: bool) {
    let kind = if calls { "calls" } else { "turns" };
    let mut items = vec![message("user", "你好")];
    let tools = vec![ToolSchema::function(
        "lookup",
        "Look up one row",
        json!({"type":"object","properties":{"row":{"type":"integer"}}}),
    )];
    let first = sample(kind, 0, &items, &tools, None);
    for i in 1..=*checkpoints.last().unwrap() {
        if calls {
            items.push(ResponseItem::FunctionCall {
                call_id: format!("c{i}"),
                name: "lookup".into(),
                arguments: json!({"row":i}).to_string(),
            });
            items.push(ResponseItem::FunctionCallOutput {
                call_id: format!("c{i}"),
                output: format!("row-{i}.").into(),
            });
        } else {
            items.push(message("assistant", "已核对本轮记录。"));
            items.push(message("user", "请继续核对下一条记录。"));
        }
        if checkpoints.contains(&i) {
            sample(kind, i, &items, &tools, Some(first));
        }
    }
}

// Exercise the context panel's presence semantics separately from prefix stability.
#[test]
fn cache_usage_distinguishes_unknown_from_zero() {
    use deepagent_context::{ContextPack, ContextPolicy, ContextUsageSnapshot};
    for mode in MODES {
        let policy = ContextPolicy::for_client(
            &client(mode),
            "fixture",
            deepagent_models::ReasoningEffort::None,
        );
        let mut snapshot = ContextUsageSnapshot::from_pack(&policy, &ContextPack::default(), false);
        for (hits, expected) in [(Some(75), Some(0.75)), (None, None), (Some(0), Some(0.0))] {
            let raw = match mode {
                WireMode::Responses => json!({"input_tokens_details":{"cached_tokens":hits}}),
                WireMode::ChatCompletions => {
                    json!({"prompt_tokens_details":{"cached_tokens":hits}})
                }
                WireMode::Messages => json!({"cache_read_input_tokens":hits}),
            };
            let raw = if hits.is_none() { json!({}) } else { raw };
            let count = hits.unwrap_or_default();
            snapshot.record_reported_usage(100, count, 100 - count, Some(&raw));
            assert_eq!(snapshot.cache_hit_ratio, expected);
        }
    }
}

pub(super) async fn cache_comparison() {
    let mut registry = ToolRegistry::new();
    Catalog::Host.register(50, &mut registry).await;
    let granted = PermissionSet::developer();
    let mode = ToolSearchMode::Enabled;
    let selected: ActiveTools = Default::default();
    let initial =
        prepare_tool_manifest(&mut registry, mode, selected.clone(), 0, &granted).unwrap();
    let mut sets = vec![initial.tools];
    for name in initial.deferred_tool_names.iter().rev().take(20) {
        let result = registry
            .invoke(
                "tool_search",
                json!({"query":format!("select:{name}")}),
                &granted,
                false,
            )
            .await
            .unwrap();
        assert!(result.ok);
        let next = build_visible_tool_schemas(&registry, &granted, mode, &selected);
        assert!(next.starts_with(sets.last().unwrap()));
        assert_eq!(&next.last().unwrap().function.name, name);
        sets.push(next);
    }
    for wire in MODES {
        let client = client(wire);
        for churn in [false, true] {
            let mut items = vec![message("user", "你好")];
            let mut prev = client
                .cache_prefix_diagnostics(&request(&items, &sets[0]), None)
                .unwrap();
            let mut stable = 0;
            for tools in &sets[1..] {
                items.push(message("assistant", "done"));
                items.push(message("user", "next"));
                let req = request(&items, if churn { tools } else { &sets[0] });
                let next = client.cache_prefix_diagnostics(&req, Some(&prev)).unwrap();
                assert!(!next.cache_usage_reported && !next.item_hashes_truncated);
                assert!(next
                    .input_item_fingerprints
                    .starts_with(&prev.input_item_fingerprints));
                assert_eq!(
                    next.local_change_reason,
                    if churn {
                        "tool_schema_changed"
                    } else {
                        "history_appended"
                    }
                );
                stable += usize::from(next.local_change_reason == "history_appended");
                prev = next;
            }
            assert_eq!(stable, if churn { 0 } else { 20 });
            println!(
                "P4 {}",
                json!({"case":"prefix","wire":format!("{wire:?}"),"churn":churn,"pairs":20,"stable":stable,"provider_cache_hit_rate":null})
            );
        }
    }
}
