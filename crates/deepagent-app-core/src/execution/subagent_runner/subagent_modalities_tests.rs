//! H-71: tracked children use the parent's frozen model capability boundary.
use super::*;
use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
use deepagent_persistence::{run_store::RunStore, subagent_store::SubagentRunStore};
use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Default)]
struct Model(Arc<Mutex<Vec<Value>>>);
#[async_trait::async_trait]
impl HttpTransport for Model {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.0.clone();
        crate::sdk_http_fixture::runtime(
            crate::responses_fixture::completed(
                "h71-child",
                "h71-vision",
                crate::responses_fixture::text("h71-answer", "synthetic child answer"),
                Value::Null,
            ),
            move |request| {
                requests
                    .lock()
                    .unwrap()
                    .push(crate::sdk_http_fixture::body(request));
            },
        )
    }
    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("child modalities fixture must use SDK HTTP")
    }
}

#[tokio::test]
async fn child_override_requires_resolved_images_and_preserves_normal_text() {
    for (selected, with_image) in [("h71-vision", true), ("h71-vision", false)] {
        let root = tempfile::tempdir().unwrap();
        let model = Arc::new(Model::default());
        let mut runner = super::tests::audit_child_runner(root.path(), model.clone());
        let catalog: Vec<deepagent_models::ModelInfo> =
            serde_json::from_value(json!([{"id":"h71-vision"}])).unwrap();
        runner.client = Arc::new(ModelClient::new(
            model.clone(),
            crate::metadata_fixture::config("synthetic-placeholder", &catalog),
        ));
        runner.model = "h71-vision".into();
        let request: deepagent_builtins::SubagentRequest = serde_json::from_value(json!({
            "description":"modality control","prompt":"Continue the synthetic context.",
            "model":selected,"isolation":"shared"}))
        .unwrap();
        let history = if with_image {
            vec![serde_json::from_value(
                json!({"type":"input_message","role":"user","content":"retained image",
                "attachments":[{"id":"h71-image","kind":"image","media_type":"image/png"}]}),
            )
            .unwrap()]
        } else {
            vec![ResponseInputItem::Message {
                role: "user".into(),
                content: "retained text".into(),
            }]
        };
        let saved_history = history.clone();
        let id = "h71-child".to_owned();
        let persist = runner.begin_tracking(&id, &request, false, None).unwrap();
        assert!(persist);
        let outcome = runner
            .run_tracked(
                id.clone(),
                SubagentInput { request, history },
                None,
                None,
                persist,
                false,
            )
            .await;
        let store = SubagentRunStore::new(&runner.db);
        let record = store.get(&id).unwrap().unwrap();
        if with_image {
            assert!(outcome
                .unwrap_err()
                .to_string()
                .contains("image_input_message_unresolved"));
            assert!(model.0.lock().unwrap().is_empty());
            assert_eq!(record.state, "failed");
            let transcript: Value =
                serde_json::from_slice(&std::fs::read(record.transcript_path.unwrap()).unwrap())
                    .unwrap();
            // Durable replay assigns stable snip tags to user content. Apply
            // that existing projection to the expected item; references must
            // still match exactly, not merely appear somewhere as text.
            let mut expected_history = saved_history.clone();
            deepagent_runtime::tag_response_user_items(&mut expected_history);
            assert!(transcript["context"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item == &serde_json::to_value(&expected_history[0]).unwrap()));
        } else {
            outcome.unwrap();
            assert_eq!(record.state, "succeeded");
            assert_eq!(model.0.lock().unwrap().len(), 1);
        }
        let events = RunStore::new(&runner.db)
            .events_after("audit-parent", None)
            .unwrap();
        let terminal: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == "subagent_completed")
            .collect();
        assert_eq!(terminal.len(), 1);
    }
}
