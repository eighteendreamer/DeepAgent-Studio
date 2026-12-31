//! Run-scoped local discovery. Never start a process or treat a path as a grant.
use super::*;
use crate::runtime_service::{
    process::{npm_cli, path_program, physical, program_kind, program_name},
    RuntimeSource,
};
use deepagent_builtins::FsAccess;
use serde_json::{json, Value};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    #[serde(default)]
    programs: Vec<String>,
}

impl Query {
    fn parse(args: Value) -> Result<Self> {
        let query: Self =
            serde_json::from_value(args).map_err(|e| CoreError::invalid(e.to_string()))?;
        if query.programs.len() > 32 || !query.programs.iter().all(|p| program_name(p)) {
            return Err(CoreError::invalid(
                "expected up to 32 bare command names without paths or arguments",
            ));
        }
        Ok(query)
    }
}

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

    fn runtimes(
        broker: Option<&crate::RuntimeBroker>,
        query: Query,
        context: &ToolExecutionContext,
    ) -> Result<Value> {
        let mut hints = json!({});
        for name in query.programs {
            if context.is_cancelled() {
                return Err(CoreError::other("cancelled"));
            }
            if hints.get(&name).is_some() {
                continue;
            }
            hints[&name] = Self::program_hint(&name, broker);
        }
        Ok(hints)
    }

    fn program_hint(name: &str, broker: Option<&crate::RuntimeBroker>) -> Value {
        if let (Some(broker), Some(kind)) = (broker, program_kind(name)) {
            if let Some((path, source, version)) = broker.program_hint(kind) {
                if name.eq_ignore_ascii_case("npm") {
                    let env = BTreeMap::from([(
                        "PATH".into(),
                        std::env::var("PATH").unwrap_or_default(),
                    )]);
                    return match npm_cli(&path, &env).and_then(|cli| physical(&cli).ok()) {
                        Some(cli) => {
                            json!({"status":"candidate", "executable":path, "entrypoint":cli})
                        }
                        None => json!({"status":"not_found"}),
                    };
                }
                let source = match source {
                    RuntimeSource::Local => "local",
                    RuntimeSource::Managed => "managed",
                };
                return json!({"status":"candidate", "executable":path, "source":source, "cached_version":version});
            }
            return json!({"status":"not_found"});
        }
        match path_program(name, broker) {
            Some(path) => {
                let shell_required = cfg!(windows)
                    && !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
                json!({"status":"candidate", "executable":path, "source":"path", "shell_required":shell_required})
            }
            None => json!({"status":"not_found"}),
        }
    }
}

#[async_trait]
impl Tool for HostCapabilitiesTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "host_capabilities".into(),
            description: "Optional read-only host lookup. Pass any command names relevant to the task to locate them on host PATH or via SDK adapters. Omit programs for OS, workspace and backend context only. Does not execute anything. Candidates do not prove backend access or project compatibility. A miss does not rule out other installations.".into(),
            parameters: json!({"type":"object","additionalProperties":false,"properties":{
                "programs":{"type":"array","maxItems":32,"items":{"type":"string","minLength":1,"maxLength":255},
                    "description":"Bare command names, without arguments or paths."}
            }}),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    fn always_load(&self) -> bool {
        true
    }

    fn validate_input(&self, args: Value) -> Result<Value> {
        Query::parse(args.clone())?;
        Ok(args)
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
        let query = Query::parse(args)?;
        if context.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        if context.timeout().is_zero() {
            return Err(CoreError::other("host discovery timed out"));
        }
        let runtimes = if query.programs.is_empty() {
            json!({})
        } else {
            let broker = self.broker.clone();
            let worker = context.clone();
            let task = tokio::task::spawn_blocking(move || {
                Self::runtimes(broker.as_deref(), query, &worker)
            });
            tokio::select! {
                _ = context.cancelled() => return Err(CoreError::other("cancelled")),
                result = tokio::time::timeout(context.timeout(), task) =>
                    result.map_err(|_| CoreError::other("host discovery timed out"))?
                        .map_err(|e| CoreError::other(e.to_string()))??,
            }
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
        for invalid in [
            "",
            "../tool",
            "C:\\bin\\tool",
            "tool --version",
            "x;whoami",
            "a/b",
            "x|y",
        ] {
            assert!(tool.invoke(json!({"programs":[invalid]})).await.is_err());
        }
        assert!(tool
            .invoke(json!({"programs":vec!["tool"; 33]}))
            .await
            .is_err());
        assert_eq!(
            tool.invoke(json!({})).await.unwrap().value["runtimes"],
            json!({})
        );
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
                json!({"programs":["node","npm","python","java"]}),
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
    async fn arbitrary_programs_are_discovered_on_demand() {
        // Isolate PATH from other tests and prove the names need no SDK registration.
        const CHILD: &str = "DAS_DISCOVERY_FIXTURE";
        if std::env::var_os(CHILD).is_none() {
            let temp = tempfile::tempdir().unwrap();
            let bin = temp.path().join("custom bin");
            std::fs::create_dir(&bin).unwrap();
            for name in ["dotnet", "dart", "my-tool.7", "c++"] {
                let path = bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
                std::fs::write(&path, b"not an executable image").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                        .unwrap();
                }
            }
            #[cfg(windows)]
            std::fs::write(bin.join("wrapper.cmd"), b"exit /b 1").unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .env(CHILD, &bin)
                .env("PATH", &bin)
                .env("PATHEXT", ".EXE;.CMD")
                .arg("arbitrary_programs_are_discovered_on_demand")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let bin = PathBuf::from(std::env::var_os(CHILD).unwrap());
        let host = host(&bin, FsAccess::ReadOnly);
        for name in ["dotnet", "dart", "my-tool.7", "c++"] {
            let result = host
                .invoke(json!({"programs":[name,name,"absent"]}))
                .await
                .unwrap();
            let found = &result.value["runtimes"];
            assert_eq!(found.as_object().unwrap().len(), 2);
            assert_eq!(
                found[name]["executable"],
                json!(bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
            );
            assert_eq!(found["absent"]["status"], "not_found");
            let resolved = host
                .broker
                .as_ref()
                .unwrap()
                .resolve_program(name, &WorkspaceRoot::new(&bin), false, false)
                .unwrap();
            assert_eq!(
                json!(resolved.program.executable),
                found[name]["executable"]
            );
            assert!(resolved.program.readonly_runtime_paths.is_empty());
        }
        #[cfg(windows)]
        assert_eq!(
            host.invoke(json!({"programs":["wrapper"]}))
                .await
                .unwrap()
                .value["runtimes"]["wrapper"]["shell_required"],
            true
        );
        let outside = tempfile::tempdir().unwrap();
        assert!(host
            .broker
            .as_ref()
            .unwrap()
            .resolve_program("dart", &WorkspaceRoot::new(outside.path()), false, false)
            .is_err());
    }

    #[tokio::test]
    #[ignore = "requires Node, npm, dotnet and Git on the local host"]
    async fn host_capabilities_matches_approved_program_probes() {
        let dir = tempfile::tempdir().unwrap();
        let host = host(dir.path(), FsAccess::Full);
        let mut registry = ToolRegistry::new();
        for tool in process::tools(
            WorkspaceRoot::new(dir.path()).with_access(FsAccess::Full),
            host.broker.clone().unwrap(),
            Arc::new(SystemExecutor),
            None,
            None,
        ) {
            registry.register(tool).unwrap();
        }
        host.register(&mut registry, &PermissionSet::developer())
            .unwrap();
        // No discovery or version check is required before the model's own command.
        let sdks = registry
            .invoke(
                "run_process",
                json!({"program":"dotnet","args":["--list-sdks"]}),
                &PermissionSet::developer(),
                true,
            )
            .await
            .unwrap();
        assert!(
            sdks.ok && sdks.value["stdout"].as_str().is_some_and(|s| !s.is_empty()),
            "{sdks:?}"
        );
        let snapshot = registry
            .invoke(
                "host_capabilities",
                json!({"programs":["node","npm","dotnet","git","dart"]}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(
            snapshot.value["execution"]["registered_tools"],
            json!(["run_process"])
        );
        println!(
            "Dart PATH lookup {}",
            snapshot.value["runtimes"]["dart"]["status"]
        );
        for name in ["node", "npm", "dotnet", "git"] {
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
                json!({"programs":["node","npm"]}),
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
