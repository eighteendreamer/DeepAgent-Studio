#[cfg(test)]
#[path = "../../../crates/deepagent-app-core/tests/support/model_registry.rs"]
mod registry_fixture;

mod app_server;
mod args;
mod jsonl;
mod tui;

#[cfg(test)]
#[path = "../../../crates/deepagent-models/tests/support/sequence.rs"]
pub mod test_sequence;

#[cfg(test)]
#[path = "../../../crates/deepagent-models/tests/support/sdk_capture.rs"]
mod test_sdk;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use args::{CliCommand, RunOptions};
use deepagent_app_core::{
    builtin_resources, data_root, AppService, ChatService, DirectSandboxBackend,
    HarnessRunOverrides, KeychainStore, McpService, PluginRoots, PluginService, SandboxBackend,
    SandboxBackendKind, SandboxBackendRegistry, SandboxCapabilities, SandboxieBackend,
    SandboxieExecutor, SandboxieService, SkillsRoots, SkillsService, SqliteSecretStore,
    WindowsSandboxBackend, KEYCHAIN_SERVICE,
};
use deepagent_harness_protocol::{EventContext, HarnessEvent, PROTOCOL_VERSION};
use deepagent_models::{HttpTransport, ReqwestTransport};
use deepagent_persistence::Database;
use deepagent_runtime::RuntimeEvent;

fn main() {
    if deepagent_app_core::git_service::network_worker_entry() {
        return;
    }
    cli_main();
}

#[tokio::main]
async fn cli_main() {
    let raw_args: Vec<_> = std::env::args_os().collect();
    let command = match args::parse_args(raw_args) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };

    let log_writer = if matches!(command, CliCommand::Server { .. } | CliCommand::Chat(..)) {
        // `server --transport stdio` owns stdout as the machine protocol
        // channel, and the chat TUI owns stdout as its render surface; every
        // tracing line must go to stderr to keep both clean.
        deepagent_tracing::LogWriter::Stderr
    } else {
        deepagent_tracing::LogWriter::Stdout
    };

    deepagent_tracing::init(deepagent_tracing::TracingConfig {
        default_directive: "warn,deepagent=info".to_string(),
        format: deepagent_tracing::LogFormat::Pretty,
        with_location: false,
        log_writer,
    });

    let result = match command {
        CliCommand::Chat(options) => tui::run(options).await,
        CliCommand::Run(options) => run(options).await,
        CliCommand::ToolsList => tools_list().await,
        CliCommand::SandboxStatus => sandbox_status().await,
        CliCommand::Server { transport } => app_server::run(transport).await,
        CliCommand::MigrateData { dry_run, from } => migrate_data(dry_run, from.as_deref()),
        CliCommand::Uninstall {
            list,
            purge,
            assume_yes,
            ..
        } => uninstall_assets(list, purge, assume_yes),
    };

    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

async fn run(options: RunOptions) -> Result<(), String> {
    let workspace =
        std::env::current_dir().map_err(|error| format!("read current directory: {error}"))?;
    let (chat, backend_capabilities) = build_chat_service(&workspace, &options)?;
    if let Some(capabilities) = backend_capabilities {
        if !capabilities.available {
            return emit_runtime_error(options.json, "sandbox_unavailable", capabilities.message);
        }
    }

    let context = Arc::new(Mutex::new(EventContext::default()));
    let context_for_events = context.clone();
    let json = options.json;
    let on_event = move |event: RuntimeEvent| {
        if let Err(error) = emit_runtime_event(json, &context_for_events, &event) {
            eprintln!("failed to emit runtime event: {error}");
        }
    };

    let context_for_approval = context.clone();
    let chat_for_approval = chat.clone();
    let on_approval = move |approval: deepagent_app_core::ApprovalRequestDto| {
        let context = context_for_approval
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if json {
            let event = HarnessEvent::ApprovalRequested {
                approval_id: Some(approval.call_id.clone()),
                thread_id: context.thread_id,
                turn_id: context.turn_id,
                tool_name: Some(approval.tool.clone()),
                reason: approval.reason.clone(),
                scope: Some("tool".to_string()),
            };
            if let Ok(line) = jsonl::event_line(&event) {
                println!("{line}");
                let _ = io::stdout().flush();
            }
        } else {
            eprintln!(
                "approval required for {}: {} [{}]",
                approval.tool, approval.reason, approval.call_id
            );
        }

        let approved = read_approval_decision();
        match chat_for_approval.resolve_approval(&approval.call_id, approved, "cli_user") {
            Ok(true) => {}
            Ok(false) => eprintln!(
                "approval request was no longer pending: {}",
                approval.call_id
            ),
            Err(error) => eprintln!(
                "failed to persist approval response for {}: {error}",
                approval.call_id
            ),
        }
    };

    let overrides = HarnessRunOverrides {
        provider: options.provider,
        model: options.model,
        reasoning_effort: options.reasoning_effort,
        sandbox_backend: options.sandbox_backend,
        permission_profile: options.permission_profile,
    };
    let prompt = if options.prompt.is_empty() {
        "Continue the task from the existing thread.".to_string()
    } else {
        options.prompt
    };
    let thread_id = chat
        .run_in_session_with_overrides(
            &prompt,
            options.continue_thread.as_deref(),
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            overrides,
            on_event,
            on_approval,
        )
        .await
        .map_err(|error| {
            if json {
                println!("{}", jsonl::error_line("run_failed", error.to_string()));
            }
            error.to_string()
        })?;

    // The session-note pass runs as a background task. A one-shot process that
    // returns here would cancel it mid-flight, so give it a bounded window to
    // finish. Diagnostics go to stderr: stdout is the JSONL contract.
    if !chat
        .wait_for_session_memory_passes(std::time::Duration::from_secs(30))
        .await
    {
        eprintln!("warning: session-note pass still running after 30s; the note may be behind");
    }

    if !json {
        println!("thread: {thread_id}");
    }
    Ok(())
}

async fn tools_list() -> Result<(), String> {
    let workspace =
        std::env::current_dir().map_err(|error| format!("read current directory: {error}"))?;
    let (chat, _) = build_chat_service(
        &workspace,
        &RunOptions {
            prompt: String::new(),
            continue_thread: None,
            json: true,
            provider: None,
            model: None,
            sandbox_backend: Some("direct".to_string()),
            permission_profile: None,
            reasoning_effort: None,
        },
    )?;
    let descriptors = chat.tool_descriptors().map_err(|error| error.to_string())?;
    let payload = serde_json::json!({
        "type": "tool.list",
        "protocolVersion": PROTOCOL_VERSION,
        "tools": descriptors,
    });
    println!(
        "{}",
        serde_json::to_string(&payload).map_err(|error| error.to_string())?
    );
    Ok(())
}

async fn sandbox_status() -> Result<(), String> {
    let workspace =
        std::env::current_dir().map_err(|error| format!("read current directory: {error}"))?;
    let options = RunOptions {
        prompt: String::new(),
        continue_thread: None,
        json: true,
        provider: None,
        model: None,
        sandbox_backend: None,
        permission_profile: None,
        reasoning_effort: None,
    };
    let (_, capabilities) = build_chat_service(&workspace, &options)?;
    let capabilities = capabilities.unwrap_or_else(|| SandboxCapabilities {
        kind: SandboxBackendKind::Direct,
        available: true,
        supports_one_shot: true,
        supports_interactive_pty: true,
        supports_network_toggle: false,
        supports_readonly_mapping: false,
        message: "direct host execution".to_string(),
    });
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({
            "type": "sandbox.status",
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": capabilities,
        }))
        .map_err(|error| error.to_string())?
    );
    Ok(())
}

pub(crate) fn build_chat_service(
    workspace: &Path,
    options: &RunOptions,
) -> Result<(ChatService, Option<SandboxCapabilities>), String> {
    // Prepare the shared root *before* opening the database. Creating
    // `~/.deepagent/deepagent.db` first would collide with the legacy database
    // and block the same migration the desktop runs at startup.
    let preparation = deepagent_app_core::migrate::install_data_root(
        &deepagent_app_core::migrate::DataRootRequest {
            app_data_dir: None,
            extra_sources: &[],
            dry_run: false,
        },
    )
    .map_err(|error| format!("prepare the data root: {error}"))?;
    let paths = preparation.paths;
    let db_path = database_path()?;
    let db = Arc::new(Database::open(&db_path).map_err(|error| format!("open database: {error}"))?);
    let transport: Arc<dyn HttpTransport> = Arc::new(ReqwestTransport::new());
    // Credentials are one encrypted record in the shared SQLite store, wrapped by
    // the same OS-keychain secret the desktop uses. Wrapping it from the
    // environment instead would make the desktop's stored key undecryptable here,
    // which is why the terminal used to look like it had no API configuration.
    let secrets = Arc::new(SqliteSecretStore::new(
        db.clone(),
        Arc::new(KeychainStore::new(KEYCHAIN_SERVICE)),
    ));
    let settings = Arc::new(deepagent_app_core::SettingsService::new(
        db.clone(),
        transport.clone(),
        secrets,
    ));
    let backend_kind = options
        .sandbox_backend
        .as_deref()
        .map(SandboxBackendKind::parse)
        .unwrap_or(Some(SandboxBackendKind::Direct))
        .ok_or_else(|| {
            format!(
                "unsupported sandbox backend: {}",
                options.sandbox_backend.as_deref().unwrap_or_default()
            )
        })?;

    let (backend_registry, capabilities, sandboxie) = build_backend_registry(backend_kind);
    let (skills, plugins, mcp) = build_asset_services(workspace, &paths, Arc::clone(&db))?;
    let mut chat = ChatService::new(db, settings, transport, workspace)
        .with_sandbox_backend_registry(backend_registry)
        // Long-term memory lives in the knowledge vault, so a headless run needs
        // the same store the desktop attaches; without this the memory tools would
        // silently vanish from the CLI tool set.
        .with_headless_knowledge(workspace)
        // The same roots the desktop assembled, so the terminal sees the skills,
        // plugins and MCP servers the user already installed.
        .with_skills(skills)
        .with_plugins(plugins)
        .with_mcp(mcp);
    chat.start_plugin_preparation(Arc::new(|| {}));
    if let Some(sandboxie) = sandboxie {
        chat = chat.with_sandboxie_executor(sandboxie);
    }

    // Initialize Cron service for scheduled tasks
    let cron_service = Arc::new(deepagent_app_core::CronService::new(
        workspace,
        Arc::new(chat.clone()),
    ));
    chat = chat.with_cron(cron_service.clone());

    // Reconcile both lifecycle and durable control-plane projections before
    // exposing the CLI harness. This keeps CLI restarts consistent with the
    // Desktop startup path and prevents stale actions/approvals/leases from
    // blocking a resumed session.
    AppService::from_shared(chat.database())
        .recover_unfinished_runs()
        .map_err(|error| format!("recover unfinished runs: {error}"))?;
    Ok((chat, Some(capabilities)))
}

/// Skills, plugins and MCP, wired over one root pair: user assets in
/// `UserPaths`, built-ins in the installer's resource directory — exactly like
/// the desktop shell's wiring.
type AssetServices = (
    Arc<Mutex<SkillsService>>,
    Arc<PluginService>,
    Arc<McpService>,
);

fn build_asset_services(
    workspace: &Path,
    paths: &data_root::UserPaths,
    db: Arc<Database>,
) -> Result<AssetServices, String> {
    let resource_dir = builtin_resources::install_resource_dir().unwrap_or_default();
    let skills = Arc::new(Mutex::new(
        SkillsService::open_v2(SkillsRoots {
            builtin: builtin_resources::locate_builtin_skills_dir(&resource_dir),
            user: paths.skills_user.clone(),
            marketplace: paths.skills_marketplace.clone(),
            workspace: Some(workspace.join(".deepagent").join("skills")),
        })
        .map_err(|error| format!("open skills service: {error}"))?
        .with_state_root(&paths.root),
    ));
    let bundle = builtin_resources::install_resource_dir()
        .map(|dir| builtin_resources::locate_builtin_plugins_dir(&dir, None));
    let builtin =
        deepagent_app_core::plugin_storage::prepare_builtin_plugins(paths, bundle.as_deref())
            .map_err(|error| format!("prepare managed built-in plugins: {error}"))?;
    let plugins = Arc::new(
        PluginService::new(
            PluginRoots {
                session: builtin_resources::session_plugin_roots_from_env(),
                builtin,
                workspace: Some(workspace.join(".deepagent").join("plugins")),
                personal: paths.plugins.clone(),
            },
            &paths.root,
        )
        .with_database(db.clone())
        .map_err(|error| format!("initialize plugin database catalog: {error}"))?,
    );
    Ok((skills, plugins, Arc::new(McpService::new(db))))
}

/// Move an older data root into `~/.deepagent`, through the same installer the
/// desktop shell runs. The platform app-data root is discovered automatically;
/// `--from` adds a root the CLI cannot know about (a second machine's folder, an
/// unusual install layout).
fn migrate_data(dry_run: bool, from: Option<&str>) -> Result<(), String> {
    let mut extra_sources: Vec<PathBuf> = Vec::new();
    if let Some(from) = from {
        let explicit = PathBuf::from(from);
        if !explicit.is_dir() {
            return Err(format!("--from is not a directory: {}", explicit.display()));
        }
        extra_sources.push(explicit);
    }
    let preparation = deepagent_app_core::migrate::install_data_root(
        &deepagent_app_core::migrate::DataRootRequest {
            app_data_dir: None,
            extra_sources: &extra_sources,
            dry_run,
        },
    )
    .map_err(|error| error.to_string())?;

    let verb = if dry_run { "would move" } else { "moved" };
    for report in &preparation.reports {
        if report.skipped {
            println!("{}: no DeepAgent data to migrate", report.source.display());
            continue;
        }
        println!(
            "{}: {verb} {} entries -> {}",
            report.source.display(),
            report.moved.len(),
            report.target.display()
        );
        for entry in &report.moved {
            println!("  {}", entry.display());
        }
    }
    if dry_run {
        println!(
            "dry run: nothing was moved. After a real move, entries written by an older \
             layout are re-placed under files/ ({}).",
            deepagent_app_core::migrate::layout_fold_sources().join(", ")
        );
        return Ok(());
    }
    println!(
        "data root is {} ({} layout entries folded)",
        preparation.paths.root.display(),
        preparation.folded
    );
    Ok(())
}

/// Ask the operator before deleting. A non-interactive reader (the NSIS hook
/// passes `--yes`, a piped stdin has nothing to give) resolves to "no".
fn confirm(prompt: &str) -> Result<bool, String> {
    print!("{prompt} [y/N] ");
    io::stdout()
        .flush()
        .map_err(|error| format!("flush prompt: {error}"))?;
    let mut line = String::new();
    let read = io::stdin()
        .read_line(&mut line)
        .map_err(|error| format!("read answer: {error}"))?;
    if read == 0 {
        println!();
        return Ok(false);
    }
    Ok(matches!(
        line.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

/// `deepagent uninstall`: reverse what the install ledger says this program wrote.
fn uninstall_assets(list: bool, purge: bool, assume_yes: bool) -> Result<(), String> {
    use deepagent_app_core::uninstall;
    let paths = data_root::UserPaths::resolve().map_err(|error| error.to_string())?;

    if list {
        let entries = uninstall::plan(&paths).map_err(|error| error.to_string())?;
        if entries.is_empty() {
            println!("{}: nothing recorded", paths.root.display());
            return Ok(());
        }
        println!(
            "{} asset(s) recorded under {}:",
            entries.len(),
            paths.root.display()
        );
        for entry in &entries {
            println!(
                "  {:<7} {:<26} {:<10} {} <- {}",
                entry.kind.as_str(),
                entry.id,
                entry.version.as_deref().unwrap_or("-"),
                entry.path,
                entry.source.spec,
            );
        }
        println!(
            "sessions ({}) are not listed: they are your data, not an install asset.",
            data_root::DATABASE_FILE
        );
        return Ok(());
    }

    let what = if purge {
        "delete every recorded asset, the session database and the managed files"
    } else {
        "delete every recorded asset (sessions and credentials stay)"
    };
    if !assume_yes && !confirm(&format!("{what}? "))? {
        println!("cancelled: nothing was deleted");
        return Ok(());
    }

    let outcome = if purge {
        uninstall::purge(&paths)
    } else {
        uninstall::uninstall_installed(&paths)
    }
    .map_err(|error| error.to_string())?;

    for item in &outcome.removed {
        println!("removed {:<7} {}", item.kind.as_str(), item.path.display());
    }
    for path in &outcome.purged {
        println!("purged    {}", path.display());
    }
    for (id, reason) in &outcome.refused {
        println!("refused {id}: {reason}");
    }
    for (id, reason) in &outcome.failed {
        println!("failed {id}: {reason}");
    }
    if !outcome.is_clean() {
        return Err(format!(
            "uninstall did not finish: {} removed, {} failed, {} refused",
            outcome.removed.len(),
            outcome.failed.len(),
            outcome.refused.len()
        ));
    }
    println!(
        "uninstalled {} asset(s){};{}",
        outcome.removed.len(),
        if outcome.purged.is_empty() {
            String::new()
        } else {
            format!(", {} scope item(s)", outcome.purged.len())
        },
        if purge {
            format!(" {} is left empty", paths.root.display())
        } else {
            format!(" sessions under {} were kept", paths.database.display())
        }
    );
    Ok(())
}

fn build_backend_registry(
    kind: SandboxBackendKind,
) -> (
    Arc<SandboxBackendRegistry>,
    SandboxCapabilities,
    Option<Arc<SandboxieExecutor>>,
) {
    let direct: Arc<dyn SandboxBackend> = Arc::new(DirectSandboxBackend::new());
    let sandboxie_service = Arc::new(SandboxieService::new(None));
    let sandboxie_executor = Arc::new(SandboxieExecutor::new(sandboxie_service));
    let sandboxie: Arc<dyn SandboxBackend> =
        Arc::new(SandboxieBackend::new(sandboxie_executor.clone()));
    let windows: Arc<dyn SandboxBackend> = Arc::new(WindowsSandboxBackend::new(
        std::env::temp_dir().join("deepagent-windows-sandbox"),
    ));
    let registry = Arc::new(SandboxBackendRegistry::new(
        kind,
        vec![direct, sandboxie, windows],
    ));
    let capabilities = registry
        .capabilities(kind)
        .expect("all built-in sandbox backends are registered");
    (registry, capabilities, Some(sandboxie_executor))
}

fn database_path() -> Result<PathBuf, String> {
    // One shared rule with the desktop shell: DEEPAGENT_DB_PATH, then
    // DEEPAGENT_DATA_ROOT, then `~/.deepagent/deepagent.db`.
    deepagent_app_core::data_root::resolve_database_path().map_err(|error| error.to_string())
}

fn emit_runtime_event(
    json: bool,
    context: &Arc<Mutex<EventContext>>,
    event: &RuntimeEvent,
) -> Result<(), String> {
    let mut guard = context
        .lock()
        .map_err(|_| "event context lock poisoned".to_string())?;
    let line = jsonl::project_runtime_event_line(event, &guard)?;
    if let Some(line) = line {
        if json {
            println!("{line}");
            let _ = io::stdout().flush();
        } else {
            print_human_event(event);
        }
    }
    match event {
        RuntimeEvent::SessionRegistered { session_id, .. } => {
            guard.thread_id = Some(session_id.clone());
        }
        RuntimeEvent::RunStarted { task_id } => {
            guard.turn_id = Some(task_id.clone());
        }
        _ => {}
    }
    Ok(())
}

fn emit_runtime_error(json: bool, code: &str, message: String) -> Result<(), String> {
    if json {
        println!("{}", jsonl::error_line(code, &message));
    }
    Err(message)
}

fn print_human_event(event: &RuntimeEvent) {
    match event {
        RuntimeEvent::ContentDelta { text } => print!("{text}"),
        RuntimeEvent::ReasoningDelta { .. } => {}
        RuntimeEvent::RunCompleted { message, .. } => println!("\n{message}"),
        RuntimeEvent::RunFailed { reason } => eprintln!("run failed: {reason}"),
        RuntimeEvent::RunCancelled { .. } => eprintln!("run interrupted"),
        _ => {}
    }
    let _ = io::stdout().flush();
}

pub(crate) fn read_approval_decision() -> bool {
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    let trimmed = line.trim();
    if trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("yes")
        || trimmed.eq_ignore_ascii_case("y")
    {
        return true;
    }
    serde_json::from_str::<serde_json::Value>(trimmed)
        .ok()
        .and_then(|value| value.get("approved").and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}
