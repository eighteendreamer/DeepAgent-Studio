use super::*;
use deepagent_builtins::SubagentOutcome;

pub(in crate::agent_cli) async fn run<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    request: &AgentCliExecution,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<SubagentOutcome> {
    initialize(wire, callbacks).await?;
    wire.send(json!({"type":"user","session_id":"","message":{"role":"user","content":request.prompt},"parent_tool_use_id":null})).await?;
    run_turn(wire, callbacks).await
}

pub(super) async fn initialize<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<()> {
    wire.send(json!({"type":"control_request","request_id":"initialize","request":{"subtype":"initialize"}})).await?;
    loop {
        let frame = wire.recv().await?;
        if frame["type"] == "control_response" && frame["response"]["request_id"] == "initialize" {
            if frame["response"]["subtype"] != "success" {
                return Err(CoreError::other("Claude SDK initialization rejected"));
            }
            break;
        }
        control(wire, &frame, callbacks).await?;
    }
    callbacks.progress("initialized", "Claude Code SDK 控制通道已连接");
    Ok(())
}

async fn run_turn<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<SubagentOutcome> {
    let mut tool_use_count = 0;
    loop {
        let frame = wire.recv().await?;
        match frame["type"].as_str() {
            Some("control_request") => control(wire, &frame, callbacks).await?,
            Some("assistant") => {
                if let Some(blocks) = frame["message"]["content"].as_array() {
                    for block in blocks {
                        if block["type"] == "tool_use" {
                            tool_use_count += 1;
                            callbacks.progress(
                                "tool",
                                &serde_json::to_string(
                                    &deepagent_core::redaction::scrub_secrets_value(block.clone()),
                                )?,
                            );
                        }
                        if block["type"] == "text" {
                            callbacks
                                .progress("message", block["text"].as_str().unwrap_or_default());
                        }
                    }
                }
            }
            Some("result") => {
                if frame["subtype"] != "success" || frame["is_error"].as_bool() != Some(false) {
                    let detail = serde_json::to_string(
                        &deepagent_core::redaction::scrub_secrets_value(
                            json!({"subtype":frame["subtype"],"errors":frame["errors"],"result":frame["result"]}),
                        ),
                    )?;
                    return Err(CoreError::other(format!(
                        "Claude task failed: {}",
                        detail.chars().take(4000).collect::<String>()
                    )));
                }
                let mut result = String::new();
                bounded_append(&mut result, text(&frame, "result")?)?;
                let tokens = frame["usage"]["input_tokens"]
                    .as_u64()
                    .unwrap_or(0)
                    .saturating_add(frame["usage"]["output_tokens"].as_u64().unwrap_or(0));
                return Ok(SubagentOutcome {
                    result,
                    tool_use_count,
                    tokens,
                    ..Default::default()
                });
            }
            _ => {}
        }
    }
}

async fn control<R: AsyncBufRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut Wire<R, W>,
    frame: &Value,
    callbacks: &dyn AgentCliCallbacks,
) -> Result<()> {
    if frame["type"] != "control_request" {
        return Ok(());
    }
    let id = text(frame, "request_id")?;
    let request = &frame["request"];
    let response = if request["subtype"] == "can_use_tool" {
        let tool = text(request, "tool_name")?;
        let allowed = callbacks.approve(id, tool, request["input"].clone()).await;
        let result = if allowed {
            json!({"behavior":"allow","updatedInput":request["input"]})
        } else {
            json!({"behavior":"deny","message":"Denied by DeepAgent permission policy"})
        };
        json!({"subtype":"success","request_id":id,"response":result})
    } else {
        json!({"subtype":"error","request_id":id,"error":"Unsupported host control request"})
    };
    wire.send(json!({"type":"control_response","response":response}))
        .await
}
