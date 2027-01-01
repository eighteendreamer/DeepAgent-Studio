//! Resolve only indexed tool results owned by the admitted session.
use super::*;
use deepagent_core::id::SessionId;
use deepagent_persistence::artifact_store::{ArtifactKind, ArtifactStore};
use deepagent_persistence::run_store::RunStore;
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Clone)]
pub(super) struct ArtifactRead {
    pub db: Arc<Database>,
    pub session: SessionId,
    pub project: Option<String>,
    pub root: PathBuf,
}

#[async_trait]
impl Tool for ArtifactRead {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "artifact_read".into(),
            description: "Read a verified byte range of a tool-result artifact in this session. Offset is zero-based. Returns UTF-8 or base64 for non-text ranges.".into(),
            parameters: serde_json::json!({"type":"object","properties":{
                "artifact_id":{"type":"string","minLength":1},
                "offset":{"type":"integer","minimum":0,"default":0},
                "limit":{"type":"integer","minimum":1,"maximum":65536,"default":8192}
            },"required":["artifact_id"],"additionalProperties":false}),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        args: serde_json::Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let reader = self.clone();
        tokio::task::spawn_blocking(move || reader.read(args, context))
            .await
            .map_err(|_| CoreError::other("artifact read worker failed"))?
    }
}

impl ArtifactRead {
    fn read(&self, args: serde_json::Value, context: ToolExecutionContext) -> Result<ToolOutput> {
        use base64::Engine;
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Range {
            artifact_id: String,
            #[serde(default)]
            offset: u64,
            limit: Option<u64>,
        }
        let Range {
            artifact_id,
            offset,
            limit,
        } = serde_json::from_value(args)
            .map_err(|_| CoreError::invalid("invalid artifact range"))?;
        let limit = limit.unwrap_or(8192);
        let missing = || CoreError::not_found("tool result unavailable for this session");
        let invalid = || CoreError::invalid("invalid artifact byte range");
        if !(1..=65536).contains(&limit) {
            return Err(invalid());
        }
        ArtifactStore::validate_id(&artifact_id)?;
        let artifact = ArtifactStore::new(&self.db)
            .get(&artifact_id)?
            .filter(|a| {
                a.kind == ArtifactKind::ToolResult
                    && a.workspace_id
                        .as_ref()
                        .is_none_or(|w| Some(w) == self.project.as_ref())
            })
            .ok_or_else(missing)?;
        let run = RunStore::new(&self.db)
            .get(artifact.run_id.as_deref().ok_or_else(missing)?)?
            .ok_or_else(missing)?;
        if run.session_id != self.session.to_string()
            || EventStore::new(&self.db)
                .get_session(self.session)?
                .ok_or_else(missing)?
                .project
                != self.project
        {
            return Err(missing());
        }
        let root = self.root.canonicalize().map_err(|_| missing())?;
        let path = Path::new(&artifact.path)
            .canonicalize()
            .map_err(|_| missing())?;
        if path.parent() != Some(root.as_path())
            || path.file_stem().and_then(|v| v.to_str()) != Some(artifact_id.as_str())
        {
            return Err(missing());
        }
        let mut file = std::fs::File::open(path).map_err(|_| missing())?;
        let metadata = file.metadata().map_err(|_| missing())?;
        let size = metadata.len();
        if !metadata.is_file() || u64::try_from(artifact.byte_size).ok() != Some(size) {
            return Err(CoreError::invalid("artifact size mismatch"));
        }
        if offset > size {
            return Err(invalid());
        }
        let end = offset.saturating_add(limit).min(size);
        let mut range = Vec::with_capacity((end - offset) as usize);
        let mut hash = Sha256::new();
        let mut pos = 0u64;
        let mut buf = [0u8; 65536];
        let started = std::time::Instant::now();
        // Hash and select from the same stream, retaining only the requested bytes.
        loop {
            if context.is_cancelled() || started.elapsed() >= context.timeout() {
                return Err(CoreError::other("artifact read cancelled or timed out"));
            }
            let n = file.read(&mut buf).map_err(|_| missing())?;
            if n == 0 {
                break;
            }
            let next = pos + n as u64;
            if next > size {
                return Err(CoreError::invalid("artifact size changed"));
            }
            hash.update(&buf[..n]);
            let a = pos.max(offset);
            let b = next.min(end);
            if a < b {
                range.extend_from_slice(&buf[(a - pos) as usize..(b - pos) as usize]);
            }
            pos = next;
        }
        let digest = format!("sha256:{:x}", hash.finalize());
        if pos != size || artifact.digest.as_ref() != Some(&digest) {
            return Err(CoreError::invalid("artifact digest mismatch"));
        }
        let (encoding, data) = match String::from_utf8(range) {
            Ok(text) => ("utf8", text),
            Err(e) => (
                "base64",
                base64::engine::general_purpose::STANDARD.encode(e.into_bytes()),
            ),
        };
        Ok(ToolOutput::success(
            serde_json::json!({"artifact_id":artifact_id,"offset":offset,"bytes":end-offset,
            "original_bytes":size,"sha256":digest,"encoding":encoding,"data":data,"eof":end==size,"next_offset":end}),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::clock::SystemClock;
    use deepagent_runtime::{
        ToolArtifactPersistence, ToolExecutionPipeline, ToolResultBudgetConfig,
    };
    use deepagent_tools::ToolInvocation;

    struct Output;
    #[async_trait]
    impl Tool for Output {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "fixture".into(),
                description: "fixture".into(),
                parameters: serde_json::json!({"type":"object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }
        async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
            Ok(ToolOutput::success(
                serde_json::json!({"text":"a".repeat(60000)}),
            ))
        }
    }

    #[tokio::test]
    async fn artifact_read_verifies_scoped_ranges_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.sqlite");
        let root = dir.path().join("results");
        let (session, id, bytes) = {
            let db = Arc::new(Database::open(&path).unwrap());
            let session = deepagent_session::Session::create(&db, &SystemClock, None)
                .unwrap()
                .id();
            RunStore::new(&db)
                .create("fixture-run", &session.to_string(), None, 1)
                .unwrap();
            let mut registry = ToolRegistry::new();
            registry.register(Arc::new(Output)).unwrap();
            let output = ToolExecutionPipeline::new(&registry, session, PermissionSet::read_only())
                .with_result_policy(
                    ToolResultBudgetConfig {
                        output_dir: root.clone(),
                        max_tokens: 64,
                        ..Default::default()
                    },
                    None,
                )
                .with_artifact_persistence(Some(ToolArtifactPersistence::new(
                    db.clone(),
                    "fixture-run",
                )))
                .execute(ToolInvocation::new("fixture", serde_json::json!({})).with_id("call"))
                .await
                .unwrap()
                .output;
            use deepagent_core::response_item::ResponseItem::*;
            let items = vec![
                FunctionCall {
                    call_id: "call".into(),
                    name: "fixture".into(),
                    arguments: "{}".into(),
                },
                FunctionCallOutput {
                    call_id: "call".into(),
                    output: output.value.to_string().into(),
                },
                Message {
                    role: "user".into(),
                    content: "next".into(),
                },
            ];
            let store = EventStore::new(&db);
            let version = store.session_version(session).unwrap();
            let replacement = crate::context_runtime::replacement_window(&items, 2, "summary");
            assert!(crate::context_runtime::install_window(
                &db,
                session,
                "fixture",
                1000,
                200,
                "summary",
                version.event_count,
                replacement,
                version,
                Default::default(),
                None,
                None,
                &store.load_model_window(session).unwrap()
            )
            .unwrap());
            let FunctionCallOutput { output, .. } = &items[1] else {
                unreachable!()
            };
            let receipt: serde_json::Value = serde_json::from_str(&output.text()).unwrap();
            let id = receipt["artifact_id"].as_str().unwrap().to_owned();
            let record = ArtifactStore::new(&db).get(&id).unwrap().unwrap();
            assert_eq!(receipt["sha256"], record.digest.unwrap());
            assert_eq!(receipt["recoverability"], "artifact");
            (session, id, std::fs::read(record.path).unwrap())
        };
        let db = Arc::new(Database::open(&path).unwrap());
        let events = EventStore::new(&db).load_model_window(session).unwrap();
        let replay = crate::input_runtime::response_items_from_events(&events);
        assert_eq!(replay[0].client_tool_call_id(), Some("call"));
        let deepagent_core::response_item::ResponseItem::FunctionCallOutput { call_id, output } =
            &replay[1]
        else {
            panic!("missing recovered receipt")
        };
        assert_eq!(call_id, "call");
        let receipt: serde_json::Value = serde_json::from_str(&output.text()).unwrap();
        assert_eq!(receipt["artifact_id"], id);
        let mut tool = ArtifactRead {
            session,
            db,
            root: root.clone(),
            project: None,
        };
        let args = serde_json::json!({"artifact_id":receipt["artifact_id"],"offset":3,"limit":19});
        let out = tool.invoke(args.clone()).await.unwrap();
        assert_eq!(
            out.value["data"].as_str().unwrap().as_bytes(),
            &bytes[3..22]
        );
        assert_eq!(out.value["next_offset"], 22);
        for (offset, limit) in [(0, 0), (0, 65537), (bytes.len() + 1, 1)] {
            assert!(tool
                .invoke(serde_json::json!({"artifact_id":id,"offset":offset,"limit":limit}))
                .await
                .is_err());
        }
        tool.session = SessionId::new();
        assert!(tool.invoke(args.clone()).await.is_err());
        tool.session = session;
        tool.project = Some("other".into());
        assert!(tool.invoke(args.clone()).await.is_err());
        tool.project = None;
        let mut changed = bytes;
        changed[33] ^= 1;
        std::fs::write(root.join(format!("{id}.json")), changed).unwrap();
        assert!(tool
            .invoke(args)
            .await
            .unwrap_err()
            .to_string()
            .contains("digest mismatch"));
    }
}
