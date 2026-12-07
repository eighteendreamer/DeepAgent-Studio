//! Successful tool receipts must reach the terminal summary in every dispatch mode.
use super::*;
use crate::{agent::testing::ScriptedAgent, events::ChannelSink};
use async_trait::async_trait;
use deepagent_core::clock::FixedClock;
use deepagent_persistence::Database;
use deepagent_tools::{PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolInvocation, ToolOutput};
use std::sync::Arc;

struct ReceiptTool;

#[async_trait]
impl Tool for ReceiptTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "write_file".into(),
            description: "Synthetic receipts only; does not write files".into(),
            parameters: serde_json::json!({"type":"object"}),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let mut output = ToolOutput::success(serde_json::json!({
            "path": args["path"], "lines_added": 3, "lines_removed": 1
        }));
        output.ok = args["fail"] != true;
        Ok(output)
    }
}

#[tokio::test]
async fn edited_file_receipts_survive_serial_and_batch_dispatch() {
    for batch in [false, true] {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("file summary").unwrap();
        let calls = [
            ("first", "a.txt", false),
            ("second", "a.txt", false),
            ("failed", "failed.txt", true),
        ]
        .map(|(id, path, fail)| {
            ToolInvocation::new("write_file", serde_json::json!({"path":path,"fail":fail}))
                .with_id(id)
        });
        let mut decisions = if batch {
            vec![AgentDecision::CallTools(calls.into())]
        } else {
            calls.into_iter().map(AgentDecision::CallTool).collect()
        };
        decisions.push(AgentDecision::Complete("saved".into()));
        let mut agent = ScriptedAgent::new(decisions);
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(ReceiptTool)).unwrap();
        let (sink, mut rx) = ChannelSink::new();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
            .with_events(Arc::new(sink));
        engine.run(&mut session, task, &mut agent).await.unwrap();
        let mut terminal_files = None;
        while let Ok(event) = rx.try_recv() {
            if let RuntimeEvent::RunCompleted { edited_files, .. } = event {
                terminal_files = Some(edited_files);
            }
        }
        let files = terminal_files.expect("completed notification");
        assert_eq!(files.len(), 1, "batch={batch}: only successful edits count");
        assert_eq!(files[0].path, "a.txt");
        assert_eq!((files[0].lines_added, files[0].lines_removed), (6, 2));
    }
}
