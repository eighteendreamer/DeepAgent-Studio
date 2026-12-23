//! Invocation-owned language servers. Configuration is host supplied; requests
//! use async-lsp's typed protocol and correlation. Preparing a run does no IO.
use async_lsp::{
    lsp_types::{self as lsp, notification as note, request as req},
    router::Router,
    ServerSocket,
};
use async_trait::async_trait;
use deepagent_builtins::lsp_tools::{LspBackend, LspOperation, LspQuery};
use deepagent_core::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::ControlFlow,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

#[path = "lsp_service/managed.rs"]
mod managed;
#[path = "lsp_service/readiness.rs"]
mod readiness;
#[path = "lsp_service/wire.rs"]
mod wire;
use crate::runtime_service::language_servers::LanguageServer;

/// Explicit host configuration, following Claude Code's extension mapping.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LspServerConfig {
    /// Executable resolved by the existing runtime broker, never a shell string.
    pub command: String,
    /// Fixed host arguments; the model cannot change them.
    #[serde(default)]
    pub args: Vec<String>,
    /// File extension (including dot) to LSP language ID.
    pub extension_to_language: BTreeMap<String, String>,
    /// Passed only to the initialization request.
    pub initialization_options: Option<Value>,
}

/// Immutable run-local configuration; no persistent language-server pool.
pub struct LspService {
    root: PathBuf,
    servers: BTreeMap<String, LspServerConfig>,
    runtime: Option<Arc<crate::RuntimeBroker>>,
    auto: BTreeSet<LanguageServer>,
}
impl LspService {
    /// Validate configuration without probing executables or launching servers.
    pub fn new(
        root: impl AsRef<Path>,
        servers: BTreeMap<String, LspServerConfig>,
        runtime: Option<Arc<crate::RuntimeBroker>>,
    ) -> Result<Self> {
        if servers.len() > 16 {
            return Err(CoreError::invalid(
                "at most 16 LSP servers may be configured",
            ));
        }
        let mut extensions = std::collections::HashSet::new();
        for config in servers.values() {
            if config.command.trim().is_empty()
                || config.command.contains(['\0', '\r', '\n'])
                || config.args.len() > 128
                || config.args.iter().any(|s| s.contains('\0'))
            {
                return Err(CoreError::invalid(
                    "invalid configured LSP executable or arguments",
                ));
            }
            if config.extension_to_language.is_empty() || config.extension_to_language.len() > 64 {
                return Err(CoreError::invalid("LSP requires 1–64 extension mappings"));
            }
            for (ext, language) in &config.extension_to_language {
                if !ext.starts_with('.')
                    || ext.len() < 2
                    || ext.contains(['/', '\\', '\0'])
                    || language.is_empty()
                    || language.len() > 128
                    || !extensions.insert(ext.to_ascii_lowercase())
                {
                    return Err(CoreError::invalid(
                        "invalid or ambiguous LSP extension mapping",
                    ));
                }
            }
        }
        Ok(Self {
            root: root.as_ref().to_path_buf(),
            servers,
            runtime,
            auto: BTreeSet::new(),
        })
    }

    /// Enable host presets without probing or spawning anything during run preparation.
    pub fn with_auto_detection(mut self, allowed: BTreeSet<LanguageServer>) -> Self {
        if self.runtime.is_some() {
            self.auto = allowed;
        }
        self
    }

    async fn execute(&self, query: LspQuery, context: &ToolExecutionContext) -> Result<Value> {
        let extension = format!(
            ".{}",
            query
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
        )
        .to_ascii_lowercase();
        let configured = self.servers.iter().find_map(|(name, config)| {
            config
                .extension_to_language
                .iter()
                .find(|(e, _)| e.eq_ignore_ascii_case(&extension))
                .map(|(_, language)| (name.clone(), config.clone(), language.clone()))
        });
        let automatic =
            LanguageServer::for_path(&query.path).filter(|kind| self.auto.contains(kind));
        let name = configured
            .as_ref()
            .map(|(name, _, _)| name.clone())
            .or_else(|| automatic.map(|kind| kind.name().into()))
            .ok_or_else(|| {
                CoreError::invalid("no host-configured language server for this extension")
            })?;
        let root = self.root.clone();
        let runtime = self.runtime.clone();
        let source = query.path.clone();
        let launch = context.child();
        let _launch_drop = launch.cancellation_token().drop_guard();
        let deadline = tokio::time::Instant::now() + context.timeout();
        let worker = tokio::task::spawn_blocking(move || {
            if launch.is_cancelled() {
                return Err(CoreError::other("LSP cancelled before runtime resolution"));
            }
            let (config, language, scratch) = match configured {
                Some((_, config, language)) => (config, language, None),
                None => {
                    let kind = automatic
                        .ok_or_else(|| CoreError::invalid("automatic LSP selection missing"))?;
                    let resolved = managed::resolve(
                        kind,
                        &source,
                        &root,
                        runtime
                            .as_deref()
                            .ok_or_else(|| CoreError::invalid("runtime broker unavailable"))?,
                    )?;
                    (
                        resolved.config,
                        kind.language_id(&source).to_owned(),
                        resolved.scratch,
                    )
                }
            };
            let options = config.initialization_options.clone();
            let (program, env) = match runtime {
                Some(runtime) => (
                    if Path::new(&config.command).is_absolute() {
                        PathBuf::from(&config.command)
                    } else {
                        runtime.resolve_command(&config.command, Some(&root))?
                    },
                    runtime.build_process_environment(Some(&root)),
                ),
                None => (PathBuf::from(config.command), BTreeMap::new()),
            };
            if launch.is_cancelled() {
                return Err(CoreError::other("LSP cancelled before spawn"));
            }
            let mut command = tokio::process::Command::new(program);
            command
                .args(config.args)
                .envs(env)
                .current_dir(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let mut process = Process::spawn(&mut command)
                .map_err(|e| CoreError::other(format!("launch configured LSP server: {e}")))?;
            process.scratch = scratch;
            Ok::<_, CoreError>((process, language, options))
        });
        let (mut process, language, options) = tokio::select! {
            biased;
            _=context.cancelled()=>return Err(CoreError::other("LSP cancelled before launch completed")),
            _=tokio::time::sleep_until(deadline)=>return Err(CoreError::other("LSP launch timed out")),
            result=worker=>result.map_err(|_|CoreError::other("LSP spawn worker failed"))??,
        };
        tracing::info!(server=%name,"LSP invocation started");
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or_else(|| CoreError::other("LSP stdout missing"))?;
        let stdin = process
            .child
            .stdin
            .take()
            .ok_or_else(|| CoreError::other("LSP stdin missing"))?;
        let stderr = process
            .child
            .stderr
            .take()
            .ok_or_else(|| CoreError::other("LSP stderr missing"))?;
        let (input, feed) = tokio::io::duplex(64 * 1024);
        let mut pump = AbortTask(tokio::spawn(wire::forward(stdout, feed)));
        // Drain without retaining or logging potentially sensitive source/paths.
        let drain = AbortTask(tokio::spawn(async move {
            tokio::io::copy(
                &mut tokio::io::BufReader::new(stderr),
                &mut tokio::io::sink(),
            )
            .await
        }));
        let (status, mut readiness) = tokio::sync::watch::channel(None);
        let (mainloop, server) = async_lsp::MainLoop::new_client(|_| {
            let mut router = Router::new(status);
            router.notification::<readiness::ServerStatusNotification>(|status, params| {
                status.send_replace(Some(params));
                ControlFlow::Continue(())
            });
            router.unhandled_notification(|_, _| ControlFlow::Continue(()));
            router.request::<req::WorkspaceConfiguration, _>(|_, params| async move {
                Ok(vec![Value::Null; params.items.len()])
            });
            router.request::<req::WorkDoneProgressCreate, _>(|_, _| async { Ok(()) });
            // All other requests, including workspace/applyEdit, remain rejected.
            router
        });
        let protocol = AbortTask(tokio::spawn(async move {
            mainloop
                .run_buffered(input.compat(), stdin.compat_write())
                .await
        }));
        let result = tokio::select! {
            biased;
            _=context.cancelled()=>Err(CoreError::other("LSP invocation cancelled")),
            _=tokio::time::sleep_until(deadline)=>Err(CoreError::other("LSP invocation timed out")),
            ended=&mut pump.0=>Err(CoreError::other(match ended {
                Ok(Err(error))=>format!("LSP framed input: {error}"),
                Ok(Ok(()))=>"LSP server closed stdout before responding".into(),
                Err(_)=>"LSP framed input task failed".into(),
            })),
            result=self.request(&server,query,language,options,&mut readiness)=>result,
        };
        // On success shutdown/exit must actually flush before we return.
        if result.is_ok() {
            match tokio::time::timeout(Duration::from_secs(1), async {
                server
                    .request::<req::Shutdown>(())
                    .await
                    .map_err(lsp_error)?;
                server.notify::<note::Exit>(()).map_err(lsp_error)?;
                process
                    .child
                    .wait()
                    .await
                    .map_err(|e| CoreError::other(format!("wait LSP exit: {e}")))?;
                Ok::<_, CoreError>(())
            })
            .await
            {
                Ok(Ok(())) => {}
                other => {
                    tracing::warn!(server=%name,graceful=other.is_ok(),"LSP graceful shutdown failed; terminating owner")
                }
            }
        }
        process.close().await?;
        drop((protocol, pump, drain));
        tracing::info!(server=%name,success=result.is_ok(),"LSP invocation closed");
        result
    }

    async fn request(
        &self,
        server: &ServerSocket,
        query: LspQuery,
        language: String,
        options: Option<Value>,
        readiness: &mut tokio::sync::watch::Receiver<Option<readiness::ServerStatus>>,
    ) -> Result<Value> {
        let root_uri = lsp::Url::from_directory_path(&self.root)
            .map_err(|_| CoreError::invalid("invalid LSP workspace path"))?;
        let uri = lsp::Url::from_file_path(&query.path)
            .map_err(|_| CoreError::invalid("invalid LSP source path"))?;
        let initialized = server
            .request::<req::Initialize>(lsp::InitializeParams {
                process_id: Some(std::process::id()),
                workspace_folders: Some(vec![lsp::WorkspaceFolder {
                    uri: root_uri,
                    name: "workspace".into(),
                }]),
                initialization_options: options,
                capabilities: lsp::ClientCapabilities {
                    window: Some(lsp::WindowClientCapabilities {
                        work_done_progress: Some(true),
                        ..Default::default()
                    }),
                    experimental: Some(serde_json::json!({"serverStatusNotification":true})),
                    general: Some(lsp::GeneralClientCapabilities {
                        position_encodings: Some(vec![lsp::PositionEncodingKind::UTF16]),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            })
            .await
            .map_err(lsp_error)?;
        if initialized
            .capabilities
            .position_encoding
            .as_ref()
            .is_some_and(|encoding| encoding != &lsp::PositionEncodingKind::UTF16)
        {
            return Err(CoreError::invalid(
                "LSP server selected unsupported position encoding",
            ));
        }
        server
            .notify::<note::Initialized>(lsp::InitializedParams {})
            .map_err(lsp_error)?;
        server
            .notify::<note::DidOpenTextDocument>(lsp::DidOpenTextDocumentParams {
                text_document: lsp::TextDocumentItem {
                    uri: uri.clone(),
                    language_id: language,
                    version: 1,
                    text: query.text,
                },
            })
            .map_err(lsp_error)?;
        // rust-analyzer may answer workspace/symbol with [] before loading the
        // workspace. Its documented quiescent notification is the readiness
        // boundary, not a delay or a retry of a possibly legitimate empty result.
        // Parsing one document does not require the project's semantic index.
        if initialized
            .server_info
            .as_ref()
            .is_some_and(|info| info.name == "rust-analyzer")
            && !matches!(query.operation, LspOperation::DocumentSymbols)
        {
            readiness::wait(readiness).await?;
        }
        let position = serde_json::json!({"textDocument":{"uri":uri},"position":{"line":query.line,"character":query.character}});
        macro_rules! request {
            ($method:ty,$params:expr) => {
                serde_json::to_value(
                    server
                        .request::<$method>(serde_json::from_value($params)?)
                        .await
                        .map_err(lsp_error)?,
                )
                .map_err(Into::into)
            };
        }
        match query.operation {
            LspOperation::Hover => request!(req::HoverRequest, position),
            LspOperation::Definition => request!(req::GotoDefinition, position),
            LspOperation::Implementation => request!(req::GotoImplementation, position),
            LspOperation::References => {
                let mut params = position;
                params["context"] = serde_json::json!({"includeDeclaration":true});
                request!(req::References, params)
            }
            LspOperation::DocumentSymbols => request!(
                req::DocumentSymbolRequest,
                serde_json::json!({"textDocument":{"uri":uri}})
            ),
            LspOperation::WorkspaceSymbols => request!(
                req::WorkspaceSymbolRequest,
                serde_json::json!({"query":query.query.unwrap_or_default()})
            ),
        }
    }
}

#[async_trait]
impl LspBackend for LspService {
    async fn query(&self, query: LspQuery, context: ToolExecutionContext) -> Result<Value> {
        if context.is_cancelled() {
            return Err(CoreError::other("LSP cancelled before launch"));
        }
        self.execute(query, &context).await
    }
}
fn lsp_error(error: async_lsp::Error) -> CoreError {
    CoreError::other(format!("LSP protocol: {error}"))
}

struct AbortTask<T>(tokio::task::JoinHandle<T>);
impl<T> Drop for AbortTask<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
struct Process {
    child: tokio::process::Child,
    #[cfg(windows)]
    job: deepagent_mcp::transports::stdio::ProcessJob,
    scratch: Option<tempfile::TempDir>,
}
impl Process {
    fn spawn(command: &mut tokio::process::Command) -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            let (child, job) = deepagent_mcp::transports::stdio::ProcessJob::spawn(command)?;
            Ok(Self {
                child,
                job,
                scratch: None,
            })
        }
        #[cfg(not(windows))]
        {
            Ok(Self {
                child: command.spawn()?,
                scratch: None,
            })
        }
    }
    async fn close(&mut self) -> Result<()> {
        #[cfg(windows)]
        self.job
            .shutdown()
            .await
            .map_err(|e| CoreError::other(format!("close LSP process tree: {e}")))?;
        if self
            .child
            .try_wait()
            .map_err(|e| CoreError::other(format!("LSP exit status: {e}")))?
            .is_none()
        {
            self.child
                .kill()
                .await
                .map_err(|e| CoreError::other(format!("kill LSP process: {e}")))?;
        }
        self.child
            .wait()
            .await
            .map_err(|e| CoreError::other(format!("reap LSP process: {e}")))?;
        Ok(())
    }
}
