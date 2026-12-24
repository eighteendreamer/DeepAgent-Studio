//! P0 synthetic baseline for the context-surface work.
//!
//! The requested desktop session is not present in this checkout, so these
//! fixtures intentionally exercise the persisted/native shapes used by the
//! production path. P2 is expected to change the preview assertion; the other
//! assertions protect ordering, pairing, and measurement behavior.

use super::*;
use deepagent_models::ModelConfig;

const SYNTHETIC_SESSION_ID: &str = "ses_01a24afc28c673d39a0fcdd9ff49d48b";

fn synthetic_agent() -> ModelAgent {
    let client = Arc::new(ModelClient::new(
        Arc::new(crate::test_sequence::mock(vec![])),
        ModelConfig::deepseek("synthetic"),
    ));
    ModelAgent::new(
        client,
        "deepseek-flash",
        "stable system rules",
        "current user goal",
        Vec::new(),
    )
    .with_cache_session(SessionId::new())
}

#[test]
fn p0_native_fixture_keeps_tool_call_and_result_paired() {
    let call_id = format!("{SYNTHETIC_SESSION_ID}:call-1");
    let history = vec![
        ResponseInputItem::Message {
            role: "user".into(),
            content: "inspect the fixture".into(),
        },
        ResponseInputItem::FunctionCall {
            call_id: call_id.clone(),
            name: "read_file".into(),
            arguments: r#"{"path":"fixture.txt"}"#.into(),
        },
        ResponseInputItem::FunctionCallOutput {
            call_id: call_id.clone(),
            output: r#"{"status":"ok","result":{"bytes":12}}"#.into(),
        },
    ];
    let agent = synthetic_agent().with_response_history(history.clone());
    let request = agent.request_for_current_history().unwrap();
    assert_eq!(&request.input[..history.len()], history.as_slice());
    let call_index = request
        .input
        .iter()
        .position(|item| matches!(item, ResponseInputItem::FunctionCall { call_id: id, .. } if id == &call_id))
        .unwrap();
    let output_index = request
        .input
        .iter()
        .position(|item| matches!(item, ResponseInputItem::FunctionCallOutput { call_id: id, .. } if id == &call_id))
        .unwrap();
    assert_eq!(output_index, call_index + 1);
}

#[test]
fn p0_request_measurement_is_repeatable_for_the_same_surface() {
    let agent = synthetic_agent();
    let request = agent.request_for_current_history().unwrap();
    let first = agent.measure_request(&request);
    let second = agent.measure_request(&request);
    assert_eq!(
        first, second,
        "same synthetic surface must have one baseline"
    );
    assert!(first.0 != 0, "baseline fingerprint must be populated");
    assert!(
        first.1.total() > 0,
        "baseline token measurement must be non-zero"
    );
}

#[tokio::test]
async fn p0_large_tool_preview_preserves_head_and_tail_after_p2() {
    use crate::tool_budget::{apply_tool_result_budget, ToolResultBudgetConfig};
    use deepagent_tools::ToolOutput;

    let dir = tempfile::tempdir().unwrap();
    let config = ToolResultBudgetConfig {
        max_tokens: 8,
        preview_tokens: 100,
        output_dir: dir.path().to_owned(),
        ..Default::default()
    };
    let value = serde_json::json!({
        "head_marker": "HEAD",
        "payload": "x".repeat(400),
        "tail_marker": "TAIL",
    });
    let output = apply_tool_result_budget(
        &config,
        SYNTHETIC_SESSION_ID,
        "read_file",
        "call-1",
        ToolOutput::success(value),
    )
    .await;
    let preview = output.value["preview"].as_str().unwrap();
    assert!(preview.contains("head_marker"));
    assert!(preview.contains("tail_marker"));
    assert_eq!(output.value["surface"], "bounded_preview");
    assert!(output.value["preview_head"].as_str().is_some());
    assert!(output.value["preview_tail"].as_str().is_some());
    assert!(output.truncated);
    assert!(output.value["saved_path"].as_str().is_some());
}
