//! Run-scoped local discovery. Never start a process or treat a path as a grant.
use super::*;
use crate::runtime_service::{
    process::{npm_cli, physical},
    RuntimeKind, RuntimeSource,
};
use deepagent_builtins::FsAccess;
use serde_json::{json, Value};

pub(super) struct HostCapabilitiesTool {
    root: PathBuf,
    access: FsAccess,
    backend: Option<&'static str>,
    broker: Option<Arc<crate::RuntimeBroker>>,
    registered: Option<Vec<String>>,
}

impl HostCapabilitiesTool {
    pub(super) fn local(request: &ToolRegistryBuildRequest<'_>) -> Option<Self> {
        if request.env_mode == Some("remote") {
            return None;
        }
        Some(Self {
            root: request.root.to_owned(),
            access: request.access,
            backend: request
                .sandbox_backend
                .map(|kind| kind.label())
                .or_else(|| {
                    (request.local_exec_mode == Some(LocalExecutionMode::Direct))
                        .then_some("direct")
                }),
            broker: request.runtime_broker.clone(),
            registered: None,
        })
    }

    pub(super) fn register(
        mut self,
        registry: &mut ToolRegistry,
        granted: &PermissionSet,
    ) -> Result<()> {
        // Capture names only. Do not retain the registry or load deferred tools.
        let mut names = Vec::new();
        for spec in registry.iter_specs() {
            if !granted.grants_all(&spec.descriptor.required_permissions)
                || spec.tool.should_defer()
            {
                continue;
            }
            if matches!(
                spec.tool.provenance(),
                ToolProvenance::Host | ToolProvenance::PluginTool { .. }
            ) {
                names.push(spec.descriptor.name.clone());
            }
        }
        self.registered = Some(names);
        registry.register(Arc::new(self))
    }

    fn workspace(&self) -> Value {
        let (read, write) = match self.access {
            FsAccess::ReadOnly => ("workspace", "none"),
            FsAccess::Workspace => ("workspace", "workspace"),
            FsAccess::ReadAnywhere => ("host", "workspace"),
            FsAccess::Full => ("host", "host"),
        };
        json!({"root":self.root, "read_scope":read, "write_scope":write, "sensitive_files_blocked":true})
    }

    fn runtimes(broker: &crate::RuntimeBroker, context: &ToolExecutionContext) -> Result<Value> {
        let mut hints = json!({});
        for kind in [RuntimeKind::Node, RuntimeKind::Python, RuntimeKind::Java] {
            if context.is_cancelled() {
                return Err(CoreError::other("cancelled"));
            }
            let Some((path, source, version)) = broker.program_hint(kind) else {
                hints[kind.command()] = json!({"status":"not_found"});
                continue;
            };
            let source = match source {
                RuntimeSource::Local => "local",
                RuntimeSource::Managed => "managed",
            };
            hints[kind.command()] = json!({
                "status":"candidate", "executable":path, "source":source, "cached_version":version
            });
            if kind == RuntimeKind::Node {
                let env =
                    BTreeMap::from([("PATH".into(), std::env::var("PATH").unwrap_or_default())]);
                hints["npm"] = match npm_cli(&path, &env).and_then(|cli| physical(&cli).ok()) {
                    Some(cli) => json!({"status":"candidate", "executable":path, "entrypoint":cli}),
                    None => json!({"status":"not_found"}),
                };
            }
        }
        if hints.get("npm").is_none() {
            hints["npm"] = json!({"status":"node_missing"});
        }
        Ok(hints)
    }
}

#[async_trait]
impl Tool for HostCapabilitiesTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "host_capabilities".into(),
            description: "Inspect host OS, workspace file policy, selected backend and host runtime candidates. Main runs include non-deferred native tools at registration. Candidates do not prove sandbox access. Prefer structured tools by name. If run_process is exposed, use intent=check_runtime with args=[] for backend verification. Current tool permissions and approvals still apply.".into(),
            parameters: json!({"type":"object","additionalProperties":false,"properties":{}}),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    fn always_load(&self) -> bool {
        true
    }

    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        if !args.as_object().is_some_and(|map| map.is_empty()) {
            return Err(CoreError::invalid("host_capabilities accepts only {}"));
        }
        if context.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        if context.timeout().is_zero() {
            return Err(CoreError::other("host discovery timed out"));
        }
        let runtimes = if let Some(broker) = self.broker.clone() {
            let worker = context.clone();
            let task = tokio::task::spawn_blocking(move || Self::runtimes(&broker, &worker));
            tokio::select! {
                _ = context.cancelled() => return Err(CoreError::other("cancelled")),
                result = tokio::time::timeout(context.timeout(), task) =>
                    result.map_err(|_| CoreError::other("host discovery timed out"))?
                        .map_err(|e| CoreError::other(e.to_string()))??,
            }
        } else {
            json!({"status":"broker_unavailable"})
        };
        Ok(ToolOutput::success(json!({
            "schema_version":1, "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
            "workspace":self.workspace(),
            "execution":{"target":"local","backend":self.backend,"registered_tools":self.registered},
            "runtimes":runtimes
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RuntimeBroker, RuntimeService, UnavailableDownloader};
    use deepagent_builtins::{SystemExecutor, WorkspaceRoot};

    fn host(root: &Path, access: FsAccess) -> HostCapabilitiesTool {
        HostCapabilitiesTool {
            root: root.to_owned(),
            access,
            backend: Some("direct"),
            broker: Some(Arc::new(RuntimeBroker::new(Arc::new(RuntimeService::new(
                &[root.join("managed")],
                Arc::new(UnavailableDownloader),
            ))))),
            registered: None,
        }
    }

    #[tokio::test]
    async fn host_capabilities_does_not_claim_unregistered_execution_or_leak_environment() {
        let dir = tempfile::tempdir().unwrap();
        for (access, read, write) in [
            (FsAccess::ReadOnly, "workspace", "none"),
            (FsAccess::Workspace, "workspace", "workspace"),
            (FsAccess::ReadAnywhere, "host", "workspace"),
            (FsAccess::Full, "host", "host"),
        ] {
            let host = host(dir.path(), access);
            let policy = host.workspace();
            assert_eq!(policy["root"], json!(dir.path()));
            assert_eq!(policy["read_scope"], read);
            assert_eq!(policy["write_scope"], write);
        }
        let host = host(dir.path(), FsAccess::ReadOnly);
        let mut registry = ToolRegistry::new();
        host.register(&mut registry, &PermissionSet::read_only())
            .unwrap();
        let tool = &registry.get("host_capabilities").unwrap().tool;
        assert!(tool.always_load() && !tool.should_defer());
        assert!(tool.invoke(json!({"program":"node"})).await.is_err());
        assert!(tool
            .invoke_with_context(
                json!({}),
                ToolExecutionContext::new(Arc::new(AtomicBool::new(true)))
            )
            .await
            .is_err());
        assert!(tool
            .invoke_with_context(
                json!({}),
                ToolExecutionContext::default().with_timeout(std::time::Duration::ZERO)
            )
            .await
            .is_err());
        let out = registry
            .invoke(
                "host_capabilities",
                json!({}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert!(out.ok);
        assert_eq!(out.value["execution"]["registered_tools"], json!([]));
        let runtimes = out.value["runtimes"].as_object().unwrap();
        for name in ["node", "npm", "python", "java"] {
            let info = &runtimes[name];
            assert!(info["status"].is_string());
            assert!(info.get("available").is_none());
            assert!(info.get("environment").is_none());
            if let Some(exe) = info["executable"].as_str() {
                assert!(Path::new(exe).is_absolute());
            }
        }
        assert!(!dir.path().join("managed/.probe-cache").exists());
    }

    #[tokio::test]
    #[ignore = "requires Node and npm on the local host"]
    async fn host_capabilities_matches_approved_node_and_npm_probes() {
        let dir = tempfile::tempdir().unwrap();
        let host = host(dir.path(), FsAccess::Workspace);
        let mut registry = ToolRegistry::new();
        for tool in process::tools(
            WorkspaceRoot::new(dir.path()),
            host.broker.clone().unwrap(),
            Arc::new(SystemExecutor),
            None,
            None,
        ) {
            registry.register(tool).unwrap();
        }
        host.register(&mut registry, &PermissionSet::developer())
            .unwrap();
        let snapshot = registry
            .invoke(
                "host_capabilities",
                json!({}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(
            snapshot.value["execution"]["registered_tools"],
            json!(["run_process"])
        );
        for name in ["node", "npm"] {
            let args = json!({"program":name,"intent":"check_runtime","args":[]});
            assert!(registry
                .invoke(
                    "run_process",
                    args.clone(),
                    &PermissionSet::developer(),
                    false
                )
                .await
                .is_err());
            let probe = registry
                .invoke("run_process", args, &PermissionSet::developer(), true)
                .await
                .unwrap();
            assert!(probe.ok, "{probe:?}");
            assert_eq!(
                snapshot.value["runtimes"][name]["executable"],
                probe.value["executable"]
            );
            assert_eq!(probe.value["available"], true);
            println!("{name} backend version {}", probe.value["version"]);
        }
        let warm = registry
            .invoke(
                "host_capabilities",
                json!({}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert!(warm.value["runtimes"]["node"]["cached_version"].is_string());
        assert!(warm.value["runtimes"]["npm"]
            .get("cached_version")
            .is_none());
    }
}
