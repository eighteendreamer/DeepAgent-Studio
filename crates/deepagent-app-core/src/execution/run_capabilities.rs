//! Capability evidence projected from the one real main-run registry.
//!
//! Only hashes and routing metadata are durable: tool descriptions, schema
//! bodies, prompts, raw settings and credentials must not become another log.
//! This is not an authorization engine; the existing tool pipeline owns that.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use deepagent_core::clock::{Clock, SystemClock};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::ToolSchema;
use deepagent_persistence::{
    run_store::{CapabilitySchema, RunStore},
    Database,
};
use deepagent_tools::{PermissionSet, ToolRegistry};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::mcp_runtime::McpLifecycleRecord;
use crate::sandbox_backend::{
    DirectSandboxBackend, SandboxBackend, SandboxBackendKind, SandboxBackendRegistry,
};
use crate::settings::{ApprovalPolicy, EffectivePermissionProfile};
use crate::tool_manifest::ToolGuide;

pub(crate) struct CapabilityContextRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) profile: EffectivePermissionProfile,
    pub(crate) permission_rules: &'a deepagent_hooks::PermissionRules,
    pub(crate) sandbox_backend: Option<SandboxBackendKind>,
    pub(crate) backends: Option<&'a SandboxBackendRegistry>,
    pub(crate) tool_search_mode: deepagent_builtins::ToolSearchMode,
    pub(crate) tool_search_threshold: usize,
    pub(crate) mcp_lifecycle: &'a [McpLifecycleRecord],
}

/// Read only metadata from the effective environment already chosen by the
/// assembler. Never resolve a second permission policy or select a fallback.
pub(crate) fn capability_context(request: CapabilityContextRequest<'_>) -> Result<Value> {
    let capabilities = request
        .sandbox_backend
        .and_then(|kind| {
            request
                .backends
                .and_then(|registry| registry.capabilities(kind))
                .or_else(|| {
                    (kind == SandboxBackendKind::Direct)
                        .then(|| DirectSandboxBackend::new().capabilities())
                })
        })
        .map(|capabilities| {
            json!({
                "kind": capabilities.kind,
                "available": capabilities.available,
                "supportsOneShot": capabilities.supports_one_shot,
                "supportsInteractivePty": capabilities.supports_interactive_pty,
                "supportsNetworkToggle": capabilities.supports_network_toggle,
                "supportsReadonlyMapping": capabilities.supports_readonly_mapping,
            })
        });
    let profile = request.profile;
    let permission_profile = json!({
        "approvalPolicy": profile.approval_policy.label(),
        "sandboxMode": profile.sandbox_mode.label(),
        "localExecutionMode": format!("{:?}", profile.local_execution_mode),
        "networkAlwaysAsk": profile.network_always_ask,
    });
    let mcp_schemas = request
        .mcp_lifecycle
        .iter()
        .map(|record| {
            json!({
                "serverId": record.server_id,
                "status": record.status,
                "configHash": record.config_hash,
                "toolSchemaHash": record.tool_schema_hash,
                "toolCount": record.tool_count,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "workspace": std::fs::canonicalize(request.root).map_err(|error|
            CoreError::other(format!("canonicalize capability workspace: {error}")))?,
        "permissionProfile": permission_profile,
        "permissionProfileHash": capability_hash(&permission_profile)?,
        "permissionRulesHash": capability_hash(request.permission_rules)?,
        "sandboxMode": profile.sandbox_mode.label(),
        "sandboxBackend": request.sandbox_backend.map(SandboxBackendKind::label),
        "sandboxCapabilities": capabilities,
        "toolSearchMode": request.tool_search_mode.label(),
        "toolSearchThreshold": request.tool_search_threshold,
        "mcpSchemas": mcp_schemas,
    }))
}

/// Content-address JSON independently of map insertion order. Array order is
/// retained, including the actual model tool ordering.
pub(crate) fn capability_hash(value: &(impl Serialize + ?Sized)) -> Result<String> {
    #[cfg(test)]
    tests::HASH_CALLS.with(|calls| calls.set(calls.get() + 1));
    fn canonical(value: Value) -> Value {
        match value {
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .collect::<BTreeMap<_, _>>()
                    .into_iter()
                    .map(|(key, value)| (key, canonical(value)))
                    .collect(),
            ),
            Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
            other => other,
        }
    }
    let value = canonical(serde_json::to_value(value)?);
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&value)?)))
}

struct CatalogSchema {
    guide: Option<ToolGuide>,
    tool: ToolSchema,
    hash: String,
}

struct ModelSchemaState {
    tools: Vec<ToolSchema>,
    projection: SchemaProjection,
    serialized: Value,
}

impl ModelSchemaState {
    fn new(tools: &[ToolSchema], projection: SchemaProjection) -> Result<Self> {
        Ok(Self {
            tools: tools.to_vec(),
            serialized: serde_json::to_value(&projection)?,
            projection,
        })
    }
}

struct WireSchemaState {
    source: Vec<ToolSchema>,
    model: String,
    wire_mode: deepagent_models::WireMode,
    tools: Vec<Value>,
    hash: String,
    number: u64,
    projection: Value,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaReference {
    name: String,
    schema_hash: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaProjection {
    generation: u64,
    schema_hash: String,
    tools: Vec<SchemaReference>,
}

/// A run-local owner over the existing RunStore. It never dispatches tools or
/// refreshes a second registry; each input is the exact schema vector consumed
/// by ModelAgent's normal source seam.
pub(crate) struct RunCapabilityRecorder {
    db: Arc<Database>,
    run_id: String,
    snapshot_id: String,
    catalog: BTreeMap<String, CatalogSchema>,
    state: Mutex<ModelSchemaState>,
    wire_state: Mutex<Option<WireSchemaState>>,
}

/// A pure projection, separate from the later durable run binding. Admission
/// can carry this exact value alongside the prepared registry, not recompute
/// an approximation of the capabilities advertised to a client.
pub(crate) struct ResolvedRunCapabilities {
    projection: Value,
    capability_hash: String,
    catalog: BTreeMap<String, CatalogSchema>,
    initial_schema: Box<ModelSchemaState>,
}

/// The exact immutable value carried by the existing admission transaction.
/// Keeping its recorder state here prevents a second registry resolution.
pub(crate) struct PreparedCapabilitySnapshot {
    pub(crate) snapshot: Value,
    catalog: BTreeMap<String, CatalogSchema>,
    initial_schema: Box<ModelSchemaState>,
}

impl PreparedCapabilitySnapshot {
    pub(crate) fn consume(self, db: Arc<Database>) -> Result<RunCapabilityRecorder> {
        let run_id = self.snapshot["runId"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("prepared capability run identity is missing"))?;
        let stored = RunStore::new(&db)
            .capability_snapshot(run_id)?
            .ok_or_else(|| CoreError::invalid("prepared capability admission is missing"))?;
        if stored != self.snapshot {
            return Err(CoreError::invalid(
                "prepared capability admission does not match",
            ));
        }
        let run_id = run_id.to_owned();
        let snapshot_id = self.snapshot["snapshotId"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("prepared capability snapshot identity is missing"))?
            .to_owned();
        Ok(RunCapabilityRecorder {
            db,
            run_id,
            snapshot_id,
            catalog: self.catalog,
            state: Mutex::new(*self.initial_schema),
            wire_state: Mutex::new(None),
        })
    }
}

impl ResolvedRunCapabilities {
    pub(crate) fn resolve(
        context: Value,
        registry: &ToolRegistry,
        tools: &[ToolSchema],
        policy: ApprovalPolicy,
    ) -> Result<Self> {
        let visible: BTreeSet<_> = tools.iter().map(|t| t.function.name.as_str()).collect();
        let mut catalog = BTreeMap::new();
        let projected = registry
            .iter_specs()
            .map(|spec| {
                let descriptor = &spec.descriptor;
                let tool = ToolSchema::function(
                    &descriptor.name,
                    &descriptor.description,
                    descriptor.parameters.clone(),
                );
                let schema_hash = capability_hash(&tool)?;
                let guide = ToolGuide::from_tool(spec.tool.as_ref());
                let guide_hash = guide.as_ref().map(|g| capability_hash(g.text.as_ref())).transpose()?;
                catalog.insert(
                    descriptor.name.clone(),
                    CatalogSchema {
                        guide,
                        tool,
                        hash: schema_hash.clone(),
                    },
                );
                let mut entry = json!({
                    "name": descriptor.name,
                    "schemaHash": schema_hash,
                    "risk": descriptor.risk,
                    "requiredPermissions": descriptor.required_permissions,
                    // `None` means host-owned, not necessarily a built-in.
                    "source": spec.tool.discovery_source().unwrap_or("host"),
                    "provenance": spec.tool.provenance(),
                    "eligibleForDeferral": spec.tool.should_defer() && !spec.tool.always_load(),
                    "initiallyVisible": visible.contains(descriptor.name.as_str()),
                    "grantedByRegistry": PermissionSet::developer().grants_all(&descriptor.required_permissions),
                    "approval": {
                        "evaluation": "invocation",
                        "riskGate": descriptor.risk.requires_approval(),
                        "policy": policy.label(),
                    },
                });
                if let Some(hash) = guide_hash {
                    entry["guideHash"] = hash.into();
                }
                Ok(entry)
            })
            .collect::<Result<Vec<_>>>()?;
        let schema = schema_projection(&catalog, tools, 0)?;
        let fingerprint = deepagent_runtime::kernel::registry_capability_fingerprint(registry)?;
        let projection = json!({
            "version": 1,
            "context": context,
            "tools": projected,
            "modelSchema": schema,
            "toolCount": fingerprint.tool_count,
            "toolSchemaHash": fingerprint.tool_schema_hash,
            "authorization": "registry_visibility_is_not_execution_authorization",
        });
        Ok(Self {
            capability_hash: capability_hash(&projection)?,
            projection,
            catalog,
            initial_schema: Box::new(ModelSchemaState::new(tools, schema)?),
        })
    }

    pub(crate) fn prepare(
        self,
        run_id: &str,
        session_id: &str,
    ) -> Result<PreparedCapabilitySnapshot> {
        let mut snapshot = self.projection;
        snapshot["runId"] = json!(run_id);
        snapshot["threadId"] = json!(session_id);
        snapshot["capabilityHash"] = json!(self.capability_hash);
        snapshot["snapshotId"] = json!(capability_hash(&snapshot)?);
        Ok(PreparedCapabilitySnapshot {
            snapshot,
            catalog: self.catalog,
            initial_schema: self.initial_schema,
        })
    }

    #[cfg(test)]
    pub(crate) fn bind(self, db: Arc<Database>, run_id: &str) -> Result<RunCapabilityRecorder> {
        let run = RunStore::new(&db)
            .get(run_id)?
            .ok_or_else(|| CoreError::invalid("capability snapshot has no admitted run"))?;
        if run.finished_at.is_some() {
            return Err(CoreError::invalid(
                "cannot bind capabilities to a terminal run",
            ));
        }
        let prepared = self.prepare(run_id, &run.session_id)?;
        RunStore::new(&db).bind_capability_snapshot(
            run_id,
            &prepared.snapshot,
            SystemClock.now().as_millis(),
        )?;
        prepared.consume(db)
    }
}

impl RunCapabilityRecorder {
    fn record_wire_tools(
        &self,
        source: &[ToolSchema],
        wire: &deepagent_models::ProviderToolSchemas,
    ) -> Result<()> {
        // Serialize projection and publication under one run-local owner.
        // Reuse never skips the store's live lifecycle/owner transaction.
        let mut state = self
            .wire_state
            .lock()
            .map_err(|_| CoreError::other("wire capability generation mutex poisoned"))?;
        if let Some(cached) = state.as_ref() {
            if cached.source == source
                && cached.model == wire.model
                && cached.wire_mode == wire.wire_mode
                && cached.tools == wire.tools
            {
                return self.publish_schema(CapabilitySchema::Wire(&cached.projection));
            }
        }
        let source_tools = source;
        // Host membership and provider serialization are distinct hash domains.
        // Associate named wire tools by identity: a codec may sort them for
        // stable prompt caching. Native unnamed tools retain source order.
        let source = {
            let model = self
                .state
                .lock()
                .map_err(|_| CoreError::other("capability generation mutex poisoned"))?;
            if model.tools == source {
                model.projection.clone()
            } else {
                schema_projection(&self.catalog, source, 0)?
            }
        };
        let mut projection = wire_schema_projection(&source, wire)?;
        let hash = capability_hash(&projection)?;
        let number = match state.as_ref() {
            None => 0,
            Some(state) if state.hash == hash => state.number,
            Some(state) => state
                .number
                .checked_add(1)
                .ok_or_else(|| CoreError::invalid("wire capability generation exhausted"))?,
        };
        projection["generation"] = json!(number);
        self.publish_schema(CapabilitySchema::Wire(&projection))?;
        *state = Some(WireSchemaState {
            source: source_tools.to_vec(),
            model: wire.model.clone(),
            wire_mode: wire.wire_mode,
            tools: wire.tools.clone(),
            hash,
            number,
            projection,
        });
        Ok(())
    }

    pub(crate) fn wire_observer(
        self: Arc<Self>,
    ) -> deepagent_runtime::model_agent::ToolSchemaObserver {
        Arc::new(move |source, wire| self.record_wire_tools(source, wire))
    }

    pub(crate) fn record_model_tools(&self, tools: &[ToolSchema]) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoreError::other("capability generation mutex poisoned"))?;
        if state.tools == tools {
            return self.publish_schema(CapabilitySchema::Model(&state.serialized));
        }
        let mut schema = schema_projection(&self.catalog, tools, state.projection.generation)?;
        if schema.schema_hash != state.projection.schema_hash {
            schema.generation = state
                .projection
                .generation
                .checked_add(1)
                .ok_or_else(|| CoreError::invalid("capability schema generation exhausted"))?;
        }
        let next = ModelSchemaState::new(tools, schema)?;
        self.publish_schema(CapabilitySchema::Model(&next.serialized))?;
        *state = next;
        Ok(())
    }

    fn publish_schema(&self, schema: CapabilitySchema<'_>) -> Result<()> {
        RunStore::new(&self.db).record_capability_schema(
            &self.run_id,
            &self.snapshot_id,
            schema,
            SystemClock.now().as_millis(),
        )
    }

    pub(crate) fn schema_source(
        self: Arc<Self>,
        source: Arc<dyn Fn() -> Vec<ToolSchema> + Send + Sync>,
    ) -> deepagent_runtime::model_agent::ToolSchemaSource {
        Arc::new(move || {
            let tools = source();
            self.record_model_tools(&tools)?;
            Ok(tools)
        })
    }
}

fn wire_schema_projection(
    source: &SchemaProjection,
    wire: &deepagent_models::ProviderToolSchemas,
) -> Result<Value> {
    let source_by_name = source
        .tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool))
        .collect::<BTreeMap<_, _>>();
    let mut seen = BTreeSet::new();
    let mut tools = Vec::new();
    for schema in &wire.tools {
        let namespace = wire.tool_kind(schema)? == "namespace";
        let members = if namespace {
            schema["tools"]
                .as_array()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| CoreError::invalid("invalid wire namespace"))?
                .as_slice()
        } else {
            std::slice::from_ref(schema)
        };
        for member in members {
            let name = if namespace {
                let ns = schema["name"]
                    .as_str()
                    .ok_or_else(|| CoreError::invalid("unnamed namespace"))?;
                let local = member["name"]
                    .as_str()
                    .ok_or_else(|| CoreError::invalid("unnamed namespace member"))?;
                format!("{ns}__{local}")
            } else if wire.tool_kind(schema)? == "tool_search" {
                "tool_search".into()
            } else if let Some(name) = wire.tool_name(schema) {
                name.to_owned()
            } else {
                source
                    .tools
                    .get(tools.len())
                    .ok_or_else(|| CoreError::invalid("unexpected unnamed tool"))?
                    .name
                    .clone()
            };
            let source = source_by_name
                .get(name.as_str())
                .ok_or_else(|| CoreError::invalid("wire schema names an unknown source tool"))?;
            if !seen.insert(&source.name) {
                return Err(CoreError::invalid("wire schema repeats a source tool"));
            }
            tools.push(json!({
                "name": source.name,
                "kind": wire.tool_kind(schema)?,
                "schemaHash": capability_hash(member)?,
            }));
        }
    }
    if source.tools.len() != tools.len() {
        return Err(CoreError::invalid(
            "wire schema does not match source tool count",
        ));
    }
    Ok(json!({
        "wireMode": match wire.wire_mode {
            deepagent_models::WireMode::Responses => "responses",
            deepagent_models::WireMode::ChatCompletions => "chat_completions",
            deepagent_models::WireMode::Messages => "messages",
        },
        "model": wire.model,
        "sourceSchemaHash": source.schema_hash,
        "schemaHash": capability_hash(&wire.tools)?,
        "tools": tools,
    }))
}

fn schema_projection(
    catalog: &BTreeMap<String, CatalogSchema>,
    tools: &[ToolSchema],
    generation: u64,
) -> Result<SchemaProjection> {
    let mut seen = BTreeSet::new();
    let mut guided = std::collections::HashSet::new();
    let schemas = tools
        .iter()
        .map(|tool| {
            let name = &tool.function.name;
            let mismatch = || {
                CoreError::invalid(
                    "model schema is not part of the resolved run capability snapshot",
                )
            };
            let admitted = catalog
                .get(name)
                .filter(|_| seen.insert(name))
                .ok_or_else(mismatch)?;
            // Reconstruct the sole permitted variant from the admitted text,
            // never from model input. All other fields must still match exactly.
            let hash = if let Some(guide) = &admitted.guide {
                let mut expected = admitted.tool.clone();
                let changed = guide.apply(&mut expected.function.description, &mut guided);
                if expected != *tool {
                    return Err(mismatch());
                }
                if changed {
                    capability_hash(tool)?
                } else {
                    admitted.hash.clone()
                }
            } else {
                if admitted.tool != *tool {
                    return Err(mismatch());
                }
                admitted.hash.clone()
            };
            Ok(SchemaReference {
                name: name.clone(),
                schema_hash: hash,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(SchemaProjection {
        generation,
        schema_hash: capability_hash(tools)?,
        tools: schemas,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_tools::{RiskLevel, Tool, ToolDescriptor, ToolOutput};

    thread_local! {
        pub(super) static HASH_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    include!("../tests/run_capabilities_reuse_tests.rs");

    struct CatalogTool(&'static str);

    #[async_trait::async_trait]
    impl Tool for CatalogTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: self.0.into(),
                description: "PRIVATE_SCHEMA_DESCRIPTION_NOT_FOR_LOGS".into(),
                parameters: json!({"type":"object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _: Value) -> Result<ToolOutput> {
            panic!("projection must not invoke a tool")
        }
    }

    fn fixture() -> (Arc<Database>, ToolRegistry, Vec<ToolSchema>) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session = deepagent_session::Session::create(&db, &SystemClock, None).unwrap();
        RunStore::new(&db)
            .create("h219-unit", &session.id().to_string(), None, 1)
            .unwrap();
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(CatalogTool("first"))).unwrap();
        registry.register(Arc::new(CatalogTool("second"))).unwrap();
        let tools = registry
            .visible_to(&PermissionSet::developer())
            .into_iter()
            .map(|d| ToolSchema::function(d.name, d.description, d.parameters))
            .collect();
        (db, registry, tools)
    }

    fn recorder(
        db: &Arc<Database>,
        registry: &ToolRegistry,
        tools: &[ToolSchema],
    ) -> RunCapabilityRecorder {
        ResolvedRunCapabilities::resolve(json!({}), registry, tools, ApprovalPolicy::AlwaysAsk)
            .unwrap()
            .bind(db.clone(), "h219-unit")
            .unwrap()
    }

    #[test]
    fn messages_wire_audit_associates_sorted_schema_with_its_source_name() {
        let (db, registry, mut tools) = fixture();
        tools.sort_by(|left, right| right.function.name.cmp(&left.function.name));
        let recorder = recorder(&db, &registry, &tools);
        let mut config = deepagent_models::ModelConfig::deepseek("synthetic")
            .with_wire_mode(deepagent_models::WireMode::Messages);
        config.base_url = "https://api.anthropic.com".into();
        let client = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
            config,
        );
        let mut wire = client
            .project_tool_schemas("claude-fixture", &tools)
            .unwrap();
        // Exercise reordered provider schemas independently of cache policy.
        wire.tools
            .sort_by(|left, right| left["name"].as_str().cmp(&right["name"].as_str()));
        assert_eq!(wire.tools[0]["name"], "first");
        recorder.record_wire_tools(&tools, &wire).unwrap();
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let saved = &events.last().unwrap().data["wireSchema"]["tools"];
        assert_eq!(saved[0]["name"], "first");
        assert_eq!(saved[1]["name"], "second");
        for (index, schema) in wire.tools.iter().enumerate() {
            assert_eq!(saved[index]["schemaHash"], capability_hash(schema).unwrap());
        }
    }

    #[test]
    fn p2_wire_namespaces_preserve_host_identity_and_reject_duplicates() {
        let (db, mut registry, _) = fixture();
        for name in ["mcp__docs__find", "mcp__docs__get", "tool_search"] {
            registry.register(Arc::new(CatalogTool(name))).unwrap();
        }
        let tools: Vec<_> = registry
            .visible_to(&PermissionSet::developer())
            .into_iter()
            .map(|d| ToolSchema::function(d.name, d.description, d.parameters))
            .collect();
        let recorder = recorder(&db, &registry, &tools);
        let mut config = deepagent_models::ModelConfig::deepseek("synthetic");
        let mut cap = config.capability("fixture");
        cap.tool_protocol = Some(deepagent_models::ToolProtocol {
            native_search: true,
            namespaces: true,
            ..Default::default()
        });
        config.capabilities.push(cap);
        let client = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::default()),
            config,
        );
        let mut wire = client.project_tool_schemas("fixture", &tools).unwrap();
        assert_eq!(wire.tools.len(), 4);
        recorder.record_wire_tools(&tools, &wire).unwrap();
        let history = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let saved = &history.last().unwrap().data["wireSchema"]["tools"];
        assert_eq!(saved.as_array().unwrap().len(), 5);
        assert!(saved
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "mcp__docs__find"));
        wire.tools.last_mut().unwrap()["tools"][1]["name"] = json!("find");
        assert!(recorder.record_wire_tools(&tools, &wire).is_err());
    }

    #[test]
    fn h219_registered_custom_test_tool_keeps_host_and_wire_hash_domains_distinct() {
        // This is an explicit test registry, not a claim that the production
        // main registry contains an apply_patch tool.
        let (db, mut registry, _) = fixture();
        registry
            .register(Arc::new(CatalogTool("apply_patch")))
            .unwrap();
        let descriptor = registry.get("apply_patch").unwrap().descriptor.clone();
        let tools = vec![ToolSchema::function(
            descriptor.name,
            descriptor.description,
            descriptor.parameters,
        )];
        let recorder = recorder(&db, &registry, &tools);
        let client = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
            deepagent_models::ModelConfig::deepseek("synthetic-placeholder"),
        );
        let wire = client.project_tool_schemas("model", &tools).unwrap();
        recorder.record_wire_tools(&tools, &wire).unwrap();
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let saved = &events.last().unwrap().data["wireSchema"]["tools"][0];
        assert_eq!(saved["kind"], "function");
        assert_eq!(
            saved["schemaHash"],
            capability_hash(&wire.tools[0]).unwrap()
        );
        assert_ne!(saved["schemaHash"], capability_hash(&tools[0]).unwrap());
        assert!(!serde_json::to_string(&events)
            .unwrap()
            .contains("PRIVATE_SCHEMA_DESCRIPTION_NOT_FOR_LOGS"));
    }

    #[test]
    fn h219_wire_generations_are_route_aware_hashed_only_and_retry_after_write_failure() {
        let (db, registry, tools) = fixture();
        let recorder = recorder(&db, &registry, &tools);
        let client = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
            deepagent_models::ModelConfig::deepseek("PRIVATE_KEY_NOT_FOR_LOGS"),
        );
        let first = client.project_tool_schemas("primary", &tools).unwrap();
        db.with_conn(|conn| conn.execute_batch("CREATE TRIGGER reject_wire BEFORE INSERT ON run_events WHEN NEW.event_type='capability_wire_snapshot' BEGIN SELECT RAISE(ABORT, 'synthetic wire write failure'); END;").map_err(|e| CoreError::Persistence(e.to_string()))).unwrap();
        assert!(recorder.record_wire_tools(&tools, &first).is_err());
        assert!(recorder.wire_state.lock().unwrap().is_none());
        db.with_conn(|conn| {
            conn.execute_batch("DROP TRIGGER reject_wire;")
                .map_err(|e| CoreError::Persistence(e.to_string()))
        })
        .unwrap();
        recorder.record_wire_tools(&tools, &first).unwrap();
        recorder.record_wire_tools(&tools, &first).unwrap();
        let fallback = client.project_tool_schemas("fallback", &tools).unwrap();
        recorder.record_wire_tools(&tools, &fallback).unwrap();
        let chat = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
            deepagent_models::ModelConfig::deepseek_chat("PRIVATE_KEY_NOT_FOR_LOGS"),
        );
        let chat = chat.project_tool_schemas("fallback", &tools).unwrap();
        recorder.record_wire_tools(&tools, &chat).unwrap();
        let bad = vec![ToolSchema::function(
            "first",
            "altered",
            json!({"type":"object"}),
        )];
        assert!(recorder
            .record_wire_tools(&bad, &client.project_tool_schemas("primary", &bad).unwrap())
            .is_err());
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let wire: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == "capability_wire_snapshot")
            .collect();
        assert_eq!(wire.len(), 3);
        for (index, event) in wire.iter().enumerate() {
            assert_eq!(event.data["wireSchema"]["generation"], index);
            assert_eq!(event.data["snapshotId"], events[1].data["snapshotId"]);
        }
        assert_eq!(
            wire[0].data["wireSchema"]["schemaHash"],
            wire[1].data["wireSchema"]["schemaHash"]
        );
        assert_ne!(
            wire[1].data["wireSchema"]["schemaHash"],
            wire[2].data["wireSchema"]["schemaHash"]
        );
        let text = serde_json::to_string(&events).unwrap();
        assert!(!text.contains("PRIVATE_SCHEMA_DESCRIPTION_NOT_FOR_LOGS"));
        assert!(!text.contains("PRIVATE_KEY_NOT_FOR_LOGS"));
    }

    #[test]
    fn h028_messages_custom_tool_kind_is_recorded_without_rewriting_its_wire_schema() {
        let (db, registry, tools) = fixture();
        let recorder = recorder(&db, &registry, &tools);
        let mut config = deepagent_models::ModelConfig::deepseek("synthetic");
        config.wire_mode = deepagent_models::WireMode::Messages;
        let client = deepagent_models::ModelClient::new(
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
            config,
        );
        let wire = client.project_tool_schemas("declared", &tools).unwrap();
        assert!(wire.tools.iter().all(|schema| schema.get("type").is_none()));
        recorder.record_wire_tools(&tools, &wire).unwrap();
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let schema = &events.last().unwrap().data["wireSchema"];
        assert_eq!(schema["wireMode"], "messages");
        assert_eq!(schema["tools"][0]["kind"], "custom");
        assert_eq!(
            schema["tools"][0]["schemaHash"],
            capability_hash(&wire.tools[0]).unwrap()
        );
        assert!(!serde_json::to_string(&events)
            .unwrap()
            .contains("PRIVATE_SCHEMA_DESCRIPTION_NOT_FOR_LOGS"));
    }

    #[test]
    fn h219_hash_is_key_order_independent_but_schema_and_array_changes_are_distinct() {
        let left: Value = serde_json::from_str(r#"{"a":{"y":2,"x":1},"b":[1,2]}"#).unwrap();
        let right: Value = serde_json::from_str(r#"{"b":[1,2],"a":{"x":1,"y":2}}"#).unwrap();
        assert_eq!(
            capability_hash(&left).unwrap(),
            capability_hash(&right).unwrap()
        );
        assert_ne!(
            capability_hash(&left).unwrap(),
            capability_hash(&json!({"a":{"x":1,"y":2},"b":[2,1]})).unwrap()
        );
        let mut schema = ToolSchema::function("first", "description", json!({"type":"object"}));
        let original = capability_hash(&schema).unwrap();
        schema.function.description.push('!');
        assert_ne!(capability_hash(&schema).unwrap(), original);
    }

    #[test]
    fn h219_schema_changes_are_validated_and_generation_only_commits_after_persistence() {
        let (db, registry, tools) = fixture();
        let recorder = recorder(&db, &registry, &tools[..1]);
        recorder.record_model_tools(&tools[..1]).unwrap();
        for invalid in [
            vec![ToolSchema::function(
                "unknown",
                "",
                json!({"type":"object"}),
            )],
            vec![tools[0].clone(), tools[0].clone()],
            vec![ToolSchema::function(
                "first",
                "changed descriptor",
                json!({"type":"object"}),
            )],
        ] {
            assert!(recorder.record_model_tools(&invalid).is_err());
        }
        db.with_conn(|conn| conn.execute_batch("CREATE TRIGGER reject_schema BEFORE INSERT ON run_events WHEN NEW.event_type='capability_schema_snapshot' BEGIN SELECT RAISE(ABORT, 'synthetic schema failure'); END;").map_err(|e| CoreError::Persistence(e.to_string()))).unwrap();
        assert!(recorder.record_model_tools(&tools).is_err());
        let before = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        assert_eq!(before.len(), 2); // Admission and the initial snapshot only.
        db.with_conn(|conn| {
            conn.execute_batch("DROP TRIGGER reject_schema;")
                .map_err(|e| CoreError::Persistence(e.to_string()))
        })
        .unwrap();
        recorder.record_model_tools(&tools).unwrap();
        recorder.record_model_tools(&tools).unwrap();
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[2].data["modelSchema"]["generation"], 1);
        assert_eq!(events[2].data["snapshotId"], events[1].data["snapshotId"]);
        assert!(!serde_json::to_string(&events)
            .unwrap()
            .contains("PRIVATE_SCHEMA_DESCRIPTION_NOT_FOR_LOGS"));
        assert_eq!(
            events.iter().map(|e| e.sequence).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn h219_terminal_model_observer_rejects_unchanged_and_changed_schemas() {
        let (db, registry, tools) = fixture();
        let recorder = recorder(&db, &registry, &tools[..1]);
        recorder.record_model_tools(&tools[..1]).unwrap();
        RunStore::new(&db)
            .finish_with_event(
                "h219-unit",
                "cancelled",
                None,
                &json!({"kind":"cancelled"}),
                None,
                2,
            )
            .unwrap();
        let before = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let accepted = [
            recorder.record_model_tools(&tools[..1]).is_ok(),
            recorder.record_model_tools(&tools).is_ok(),
        ];
        assert_eq!(
            accepted,
            [false, false],
            "a terminal owner cannot authorize another schema read"
        );
        assert_eq!(
            RunStore::new(&db).events_after("h219-unit", None).unwrap(),
            before
        );
        assert_eq!(recorder.state.lock().unwrap().projection.generation, 0);
    }

    #[test]
    fn h219_terminal_wire_observer_rejects_first_duplicate_and_changed_routes() {
        for previously_observed in [false, true] {
            let (db, registry, tools) = fixture();
            let recorder = recorder(&db, &registry, &tools);
            let client = deepagent_models::ModelClient::new(
                Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
                deepagent_models::ModelConfig::deepseek("synthetic-placeholder"),
            );
            let wire = client.project_tool_schemas("primary", &tools).unwrap();
            if previously_observed {
                recorder.record_wire_tools(&tools, &wire).unwrap();
            }
            RunStore::new(&db)
                .finish_with_event(
                    "h219-unit",
                    "succeeded",
                    None,
                    &json!({"kind":"succeeded"}),
                    None,
                    2,
                )
                .unwrap();
            let before = RunStore::new(&db).events_after("h219-unit", None).unwrap();
            let fallback = client.project_tool_schemas("fallback", &tools).unwrap();
            let accepted = [
                recorder.record_wire_tools(&tools, &wire).is_ok(),
                recorder.record_wire_tools(&tools, &fallback).is_ok(),
            ];
            assert_eq!(
                accepted,
                [false, false],
                "previously_observed={previously_observed}"
            );
            assert_eq!(
                RunStore::new(&db).events_after("h219-unit", None).unwrap(),
                before
            );
            assert_eq!(
                recorder.wire_state.lock().unwrap().is_some(),
                previously_observed
            );
        }
    }

    #[test]
    fn h219_concurrent_same_schema_publish_has_one_durable_generation() {
        let (db, registry, tools) = fixture();
        let recorder = Arc::new(recorder(&db, &registry, &tools[..1]));
        let barrier = Arc::new(std::sync::Barrier::new(16));
        let threads = (0..16)
            .map(|_| {
                let recorder = recorder.clone();
                let tools = tools.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    recorder.record_model_tools(&tools).unwrap();
                })
            })
            .collect::<Vec<_>>();
        for thread in threads {
            thread.join().unwrap();
        }
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[2].data["modelSchema"]["generation"], 1);
    }

    #[test]
    fn h219_resolution_is_read_only_and_binding_has_distinct_run_identity() {
        let (db, registry, tools) = fixture();
        let resolve = || {
            ResolvedRunCapabilities::resolve(
                json!({}),
                &registry,
                &tools,
                ApprovalPolicy::AlwaysAsk,
            )
            .unwrap()
        };
        let first = resolve();
        let second = resolve();
        assert_eq!(first.capability_hash, second.capability_hash);
        assert_eq!(
            RunStore::new(&db)
                .events_after("h219-unit", None)
                .unwrap()
                .len(),
            1
        );
        first.bind(db.clone(), "h219-unit").unwrap();
        let session = RunStore::new(&db)
            .get("h219-unit")
            .unwrap()
            .unwrap()
            .session_id;
        RunStore::new(&db)
            .create("h219-other", &session, None, 1)
            .unwrap();
        second.bind(db.clone(), "h219-other").unwrap();
        let first = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        let second = RunStore::new(&db).events_after("h219-other", None).unwrap();
        assert_eq!(
            first[1].data["capabilityHash"],
            second[1].data["capabilityHash"]
        );
        assert_ne!(first[1].data["snapshotId"], second[1].data["snapshotId"]);
    }

    #[test]
    fn h219_concurrent_initial_bind_accepts_exactly_one_snapshot() {
        let (db, registry, tools) = fixture();
        let candidates = (0..16)
            .map(|_| {
                ResolvedRunCapabilities::resolve(
                    json!({}),
                    &registry,
                    &tools,
                    ApprovalPolicy::AlwaysAsk,
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        let barrier = Arc::new(std::sync::Barrier::new(candidates.len()));
        let threads = candidates
            .into_iter()
            .map(|candidate| {
                let db = db.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    candidate.bind(db, "h219-unit").is_ok()
                })
            })
            .collect::<Vec<_>>();
        let accepted = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .filter(|accepted| *accepted)
            .count();
        assert_eq!(
            accepted, 1,
            "an admitted run must have one immutable capability snapshot"
        );
        let events = RunStore::new(&db).events_after("h219-unit", None).unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event_type == "capability.snapshot")
                .count(),
            1
        );
    }

    #[test]
    fn h219_context_tracks_effective_profile_rules_and_workspace_without_raw_rules() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let make = |root, profile, permission_rules: &deepagent_hooks::PermissionRules| {
            capability_context(CapabilityContextRequest {
                root,
                profile,
                permission_rules,
                sandbox_backend: Some(SandboxBackendKind::Direct),
                backends: None,
                tool_search_mode: deepagent_builtins::ToolSearchMode::Disabled,
                tool_search_threshold: 100,
                mcp_lifecycle: &[],
            })
            .unwrap()
        };
        let profile = crate::settings::PermissionPreset::FullAccess.to_effective_profile();
        let rules = deepagent_hooks::PermissionRules::default();
        let original = make(first.path(), profile, &rules);
        let other_workspace = make(second.path(), profile, &rules);
        assert_ne!(
            capability_hash(&original).unwrap(),
            capability_hash(&other_workspace).unwrap()
        );
        let restricted = make(
            first.path(),
            EffectivePermissionProfile {
                sandbox_mode: crate::settings::SandboxMode::ReadOnly,
                ..profile
            },
            &rules,
        );
        assert_ne!(
            original["permissionProfileHash"],
            restricted["permissionProfileHash"]
        );
        let rule = "Read(PRIVATE_RULE_PATH)";
        let other_rules = make(
            first.path(),
            profile,
            &deepagent_hooks::PermissionRules {
                deny: vec![rule.into()],
                ..Default::default()
            },
        );
        assert_ne!(
            original["permissionRulesHash"],
            other_rules["permissionRulesHash"]
        );
        assert!(!other_rules.to_string().contains(rule));
        assert_eq!(original["sandboxCapabilities"]["kind"], "direct");
    }
}
