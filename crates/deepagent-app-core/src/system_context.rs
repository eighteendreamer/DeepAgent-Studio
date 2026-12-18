use std::path::Path;

use deepagent_context::{
    ContextAssembler, ContextManifest, ContextPack, ContextPolicy, ContextSourceKind,
    HeuristicTokenizer, TokenCounter,
};
use deepagent_core::message::Message;
use deepagent_hooks::{PermissionRules, RuleDecision};
use deepagent_models::ToolSchema;

use crate::settings::SandboxMode;

/// Marker separating the stable, prefix-cacheable system prompt from dynamic
/// per-run environment context.
pub const SYSTEM_PROMPT_DYNAMIC_BOUNDARY: &str =
    deepagent_context::meter::DYNAMIC_INSTRUCTIONS_BOUNDARY;

pub(crate) const CUSTOM_INSTRUCTIONS_ORIGIN: &str = "deepagent.personalization.custom_instructions";

#[cfg(test)]
mod remote_environment_tests {
    use super::*;

    #[test]
    fn remote_environment_does_not_advertise_the_host_os_or_workspace_as_execution_target() {
        let (manifest, _) = build_system_manifest_with_instruction_sources(
            Path::new("C:/host-only-project"),
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            None,
            vec![],
            usize::MAX,
            None,
            None,
            "",
            false,
            &mut |_| {},
            true,
        );
        let environment = manifest
            .entries
            .iter()
            .find(|entry| entry.origin == "deepagent.runtime_environment")
            .unwrap();
        assert!(environment.content.contains("SSH remote"));
        assert!(!environment.content.contains("C:/host-only-project"));
        assert!(!environment
            .content
            .contains(&format!("Operating system: {}", std::env::consts::OS)));
        assert!(environment.content.contains("independent"));
    }
}

/// Build the effective system context manifest for a run: the stable,
/// prefix-cacheable base, then the dynamic environment, permissions, and
/// optional runtime-contributed blocks.
///
/// The single assembly entry for the system prompt; the named block parameters
/// make the cacheable/dynamic split explicit rather than hiding it behind a
/// struct the callers would have to re-derive.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_system_manifest(
    root: &Path,
    sandbox_mode: SandboxMode,
    output_style_block: Option<String>,
    plugin_output_style_block: Option<String>,
    tool_catalog_block: Option<String>,
    mcp_instructions_block: Option<String>,
    skill_catalog_blocks: Vec<String>,
    prompt_budget: usize,
    user_language: Option<&str>,
) -> ContextManifest {
    build_system_manifest_with_permissions(
        root,
        sandbox_mode,
        output_style_block,
        plugin_output_style_block,
        tool_catalog_block,
        mcp_instructions_block,
        skill_catalog_blocks,
        prompt_budget,
        user_language,
        None,
    )
}

/// Build the system manifest while applying the run's effective file-read
/// policy to automatic workspace enrichment. Tool-level permission hooks run
/// later, but a scanner must not read a file into model-visible context when
/// the same effective policy denies or asks for `Read`/`read_file`.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_system_manifest_with_permissions(
    root: &Path,
    sandbox_mode: SandboxMode,
    output_style_block: Option<String>,
    plugin_output_style_block: Option<String>,
    tool_catalog_block: Option<String>,
    mcp_instructions_block: Option<String>,
    skill_catalog_blocks: Vec<String>,
    prompt_budget: usize,
    user_language: Option<&str>,
    permission_rules: Option<&PermissionRules>,
) -> ContextManifest {
    build_system_manifest_with_instruction_sources(
        root,
        sandbox_mode,
        output_style_block,
        plugin_output_style_block,
        tool_catalog_block,
        mcp_instructions_block,
        skill_catalog_blocks,
        prompt_budget,
        user_language,
        permission_rules,
        "",
        true,
        &mut |_| {},
        false,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_system_manifest_with_instruction_sources(
    root: &Path,
    sandbox_mode: SandboxMode,
    output_style_block: Option<String>,
    plugin_output_style_block: Option<String>,
    tool_catalog_block: Option<String>,
    mcp_instructions_block: Option<String>,
    skill_catalog_blocks: Vec<String>,
    prompt_budget: usize,
    user_language: Option<&str>,
    permission_rules: Option<&PermissionRules>,
    custom_instructions: &str,
    workspace_context_earned: bool,
    observe_phase: &mut dyn FnMut(&'static str),
    remote_execution: bool,
) -> (ContextManifest, Vec<deepagent_context::LoadedInstruction>) {
    let today = current_date_string();
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let mut env_lines = vec![
        "# Environment".to_string(),
        format!("- Today's date: {today}"),
        "- When you need current information, use this date — especially the year — in web_search queries.".to_string(),
    ];
    if remote_execution {
        env_lines.extend([
            "- Execution target: SSH remote, already bound to the selected connection. Bash commands run remotely, not on the desktop host.".to_string(),
            "- Operating system and initial working directory: use the remote SSH snapshot attached to this turn; do not infer them from the desktop host.".to_string(),
            "- Shell commands use independent SSH channels. Login profiles initialize bash/zsh commands, but later cd, exported variables and environment activation in the visible terminal are not shared. Include cd explicitly when a different remote directory is required.".to_string(),
            "- Local filesystem tools still address the desktop host. Inspect remote files with SSH commands or remote tools.".to_string(),
        ]);
    } else {
        env_lines.push(format!("- Operating system: {os} ({arch})"));
        env_lines.push(format!("- Working directory: {cwd}", cwd = root.display()));
    }

    // Inject user language preference if configured (Claude Code pattern).
    if let Some(lang) = user_language {
        if !lang.trim().is_empty() {
            env_lines.push(format!(
                "- User's configured language: {lang}. Reply in this language for all text output. Preserve code, commands, file paths, logs, API names, and quoted text in their original language."
            ));
        }
    }

    let env_block = env_lines.join("\n");
    // The built-in output style sits INSIDE the cacheable static prefix (before
    // the dynamic boundary): it is stable across a session, so keeping it in
    // the prefix preserves the prompt-cache hit (§7.1 cache boundary).
    let style_prefix = output_style_block
        .map(|block| format!("{block}\n\n"))
        .unwrap_or_default();
    let mut assembler = ContextAssembler::new(root)
        .push(
            ContextSourceKind::System,
            "deepagent.system_prompt",
            u16::MAX,
            true,
            true,
            format!(
                "{base}\n\n{style}{boundary}",
                base = crate::system_prompt::system_prompt_base(),
                style = style_prefix,
                boundary = SYSTEM_PROMPT_DYNAMIC_BOUNDARY
            ),
        )
        .push(
            ContextSourceKind::RuntimeEnvironment,
            "deepagent.runtime_environment",
            1000,
            false,
            true,
            env_block,
        );

    observe_phase("system_environment");
    if workspace_context_earned && !remote_execution {
        if let Some(git) = deepagent_workspace::cached_git_context(root) {
            assembler = assembler.push(
                ContextSourceKind::GitContext,
                "deepagent.git_context",
                900,
                false,
                false,
                git.to_prompt_block(),
            );
        }
    }
    observe_phase("git_context");

    // Project structure (§3.1 `directory` high-value context): a bounded,
    // noise-skipping snapshot of the project layout (type, manifests, README
    // excerpt, truncated file tree) so the model has structural awareness up
    // front instead of spending turns on `list_dir`/`glob`. The scan skips
    // `target`/`node_modules`/dot-dirs and is bounded (depth 4 / 200 entries),
    // so it stays cheap even in large repos. Scan failures are non-fatal
    // (skip the block) — it is context enrichment, never required.
    if workspace_context_earned && !remote_execution && workspace_scan_allowed(permission_rules) {
        if let Ok(snapshot) = deepagent_workspace::WorkspaceScanner::default().scan(root) {
            let block = snapshot.to_context_block();
            if !block.trim().is_empty() {
                assembler = assembler.push(
                    ContextSourceKind::RuntimeEnvironment,
                    "deepagent.workspace_structure",
                    880,
                    false,
                    false,
                    block,
                );
            }
        }
    }
    observe_phase("workspace_structure");

    assembler = assembler.push(
        ContextSourceKind::PermissionContext,
        "deepagent.permissions",
        950,
        false,
        true,
        crate::permissions_prompt::sandbox_instructions(sandbox_mode),
    );

    if let Some(block) = plugin_output_style_block {
        assembler = assembler.push(
            ContextSourceKind::PluginContext,
            "deepagent.plugin_output_style",
            920,
            false,
            false,
            block,
        );
    }

    if let Some(block) = tool_catalog_block {
        assembler = assembler.push(
            ContextSourceKind::ToolCatalog,
            "deepagent.deferred_tool_catalog",
            890,
            false,
            false,
            block,
        );
    }

    // MCP server instructions (from each server's `initialize` handshake):
    // surfaced as the previously-unused `McpCatalog` source. Dynamic (not in the
    // cacheable prefix) because connected servers can change between runs.
    if let Some(block) = mcp_instructions_block {
        assembler = assembler.push(
            ContextSourceKind::McpCatalog,
            "deepagent.mcp_instructions",
            885,
            false,
            false,
            block,
        );
    }

    for (index, block) in skill_catalog_blocks.into_iter().enumerate() {
        assembler = assembler.push(
            ContextSourceKind::SkillCatalog,
            format!("deepagent.skill_catalog.{index}"),
            880,
            false,
            false,
            block,
        );
    }

    if !custom_instructions.trim().is_empty() {
        assembler = assembler.push(
            ContextSourceKind::UserInstructions,
            CUSTOM_INSTRUCTIONS_ORIGIN,
            410,
            true,
            false,
            custom_instructions,
        );
    }

    let manifest =
        assembler.assemble_with_instruction_sources(&HeuristicTokenizer::new(), prompt_budget);
    observe_phase("instructions_and_manifest");
    manifest
}

/// Workspace enrichment (git context + structure snapshot) lands only after
/// the model has actually started exploring the workspace in this conversation.
/// A fresh chat stays clean until the model itself reaches for project files —
/// the map is earned by use, not paid upfront.
pub(crate) fn workspace_context_earned(history: &[Message]) -> bool {
    const WORKSPACE_TOOL_PREFIXES: [&str; 9] = [
        "list_dir",
        "read_file",
        "glob",
        "grep",
        "git_",
        "run_command",
        "task",
        "codegraph",
        "snip",
    ];
    history.iter().any(|message| {
        message.tool_calls.iter().any(|call| {
            WORKSPACE_TOOL_PREFIXES
                .iter()
                .any(|prefix| call.name.starts_with(prefix))
        })
    })
}

fn workspace_scan_allowed(permission_rules: Option<&PermissionRules>) -> bool {
    !matches!(
        permission_rules
            .and_then(|rules| { rules.evaluate("read_file", &serde_json::Value::Null) }),
        Some(RuleDecision::Deny | RuleDecision::Ask)
    )
}

pub(crate) fn build_context_pack_snapshot(
    policy: &ContextPolicy,
    system_prompt: &str,
    history: &[Message],
    final_user_prompt: &str,
    tools: &[ToolSchema],
    compacted: bool,
    counter: &dyn TokenCounter,
) -> deepagent_context::ContextUsageSnapshot {
    let mut messages = vec![Message::system(system_prompt)];
    messages.extend_from_slice(history);
    messages.push(Message::user(final_user_prompt));
    let (instructions, items) = deepagent_models::response_items_from_messages(&messages);
    let surface = deepagent_context::measure_response_surface_with(
        counter,
        instructions.as_deref(),
        &items,
        tools,
    );
    let mut snapshot = deepagent_context::ContextUsageSnapshot::from_pack(
        policy,
        &ContextPack::default(),
        compacted,
    );
    snapshot.record_projection(surface, surface.total());
    snapshot
}

#[cfg(test)]
pub(crate) fn build_system_prompt(root: &Path) -> String {
    build_system_manifest(
        root,
        SandboxMode::WorkspaceWrite,
        None,
        None,
        None,
        None,
        Vec::new(),
        usize::MAX,
        None,
    )
    .render()
}

/// The built-in output-style prompt block for `style`, or `None` for
/// [`OutputStyle::Default`] (no injection). Wording is DeepSeek-native
/// (Claude Code output styles §7.1: structure aligned, 措辞以 DeepSeek 为准).
pub(crate) fn output_style_prompt_block(style: crate::settings::OutputStyle) -> Option<String> {
    match style {
        crate::settings::OutputStyle::Default => None,
        crate::settings::OutputStyle::Explanatory => Some(
            "# Output style: Explanatory\n\
             Alongside completing the task, add brief “Insight” notes that explain WHY \
             you chose an approach or what a non-obvious piece of code/decision does. Keep \
             insights short and skimmable; never let them slow delivery or bloat the answer."
                .to_string(),
        ),
        crate::settings::OutputStyle::Learning => Some(
            "# Output style: Learning\n\
             Act as a patient teacher: as you work, explain the concepts, trade-offs, and \
             reasoning behind each step so the user learns from the process. Prefer clear, \
             incremental explanations over terse output, but still finish the task."
                .to_string(),
        ),
    }
}

/// Today's date as `YYYY-MM-DD` (local time, falling back to UTC if the local
/// offset can't be determined). Kept dependency-light via the `time` crate.
pub(crate) fn current_date_string() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let fmt = time::macros::format_description!("[year]-[month]-[day]");
    now.format(&fmt)
        .unwrap_or_else(|_| format!("{}", now.year()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_prefix_uses_only_shared_guidance_and_selected_style() {
        let root = tempfile::tempdir().unwrap();
        for style in [None, Some("fixture style".to_string())] {
            let (manifest, _) = build_system_manifest_with_instruction_sources(
                root.path(),
                SandboxMode::WorkspaceWrite,
                style.clone(),
                None,
                None,
                None,
                vec![],
                usize::MAX,
                None,
                None,
                "",
                false,
                &mut |_| {},
                false,
            );
            let rendered = manifest.render();
            let (prefix, _) = rendered.split_once(SYSTEM_PROMPT_DYNAMIC_BOUNDARY).unwrap();
            let base = crate::system_prompt::system_prompt_base();
            let expected = style.map_or_else(|| base.to_owned(), |s| format!("{base}\n\n{s}"));
            assert!(prefix.trim() == expected.trim());
            assert!(!prefix.contains("<calibration"));
        }
    }

    #[test]
    fn current_date_is_iso_like() {
        let d = current_date_string();
        assert_eq!(d.len(), 10);
        assert_eq!(&d[4..5], "-");
        assert_eq!(&d[7..8], "-");
    }

    /// The prompt cache only pays off while the leading bytes stay identical
    /// between turns. This fences the placement rule: anything that can change
    /// from turn to turn (date, cwd, connected MCP servers, deferred tool and
    /// skill catalogs) must live after the dynamic boundary, and the pieces that
    /// are stable for the life of a session must stay inside the prefix.
    #[test]
    fn volatile_context_never_enters_the_cacheable_prefix() {
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            Some("# Built-in output style\nAnswer in prose.".to_string()),
            Some("# Plugin output style\nBe terse.".to_string()),
            Some("# Deferred tools\n- tool_search".to_string()),
            Some("# MCP server instructions\n\n## demo\nUse the demo tools.".to_string()),
            vec!["<system-reminder>\n<available-skills />\n</system-reminder>".to_string()],
            usize::MAX,
            None,
        );
        let rendered = manifest.render();
        let at = rendered
            .find(SYSTEM_PROMPT_DYNAMIC_BOUNDARY)
            .expect("the boundary is part of the system prompt");
        let (prefix, dynamic) = rendered.split_at(at);

        assert!(
            prefix.contains("Answer in prose"),
            "the built-in output style is session-stable and belongs in the prefix"
        );
        for volatile in [
            "# Environment",
            "Today's date:",
            "/work/proj",
            "# Deferred tools",
            "available-skills",
            "Use the demo tools.",
        ] {
            assert!(
                dynamic.contains(volatile),
                "{volatile} must be rendered after the boundary"
            );
            assert!(
                !prefix.contains(volatile),
                "{volatile} moved into the cacheable prefix and will break the prompt cache"
            );
        }
    }

    /// The measurable half of the cache discipline: two consecutive turns of the
    /// same session must send the same leading bytes, or the provider's implicit
    /// whole-prefix cache is cold on every turn. The volatile inputs (cwd, plugin
    /// output style, deferred tool catalog, connected MCP servers, invoked
    /// skills) are deliberately different between the two calls.
    #[test]
    fn the_cacheable_prefix_is_byte_identical_between_turns() {
        let turn_one = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            Some("# Built-in output style\nAnswer in prose.".to_string()),
            None,
            Some("# Deferred tools\n- tool_search".to_string()),
            Some("# MCP server instructions\n\n## alpha\nUse alpha.".to_string()),
            vec![
                "<system-reminder>\n<available-skills>\n<skill>a</skill>\n</available-skills>\n</system-reminder>"
                    .to_string(),
            ],
            usize::MAX,
            None,
        )
        .render();
        let turn_two = build_system_manifest(
            Path::new("/work/other-proj"),
            SandboxMode::WorkspaceWrite,
            Some("# Built-in output style\nAnswer in prose.".to_string()),
            Some("# Plugin output style\nBe terse.".to_string()),
            Some("# Deferred tools\n- tool_search\n- web_fetch".to_string()),
            Some(
                "# MCP server instructions\n\n## beta\nUse beta.\n\n## alpha\nUse alpha."
                    .to_string(),
            ),
            Vec::new(),
            usize::MAX,
            None,
        )
        .render();

        let prefix = |rendered: &str| {
            let at = rendered
                .find(SYSTEM_PROMPT_DYNAMIC_BOUNDARY)
                .expect("the boundary is part of the system prompt");
            rendered[..at].to_string()
        };
        assert_eq!(
            prefix(&turn_one),
            prefix(&turn_two),
            "bytes before the dynamic boundary drifted, so every turn is a prompt-cache miss"
        );
        // Guards the comparison above: if the volatile tail were missing, the
        // two renders would be equal and the assertion would prove nothing.
        assert_ne!(turn_one, turn_two, "the dynamic tail must still vary");

        // Negative control: the same comparison has to notice drift that really
        // is inside the prefix, or it cannot fence it either.
        let different_style = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            Some("# Built-in output style\nAnswer in bullets.".to_string()),
            None,
            None,
            None,
            Vec::new(),
            usize::MAX,
            None,
        )
        .render();
        assert_ne!(
            prefix(&turn_one),
            prefix(&different_style),
            "the comparison is blind to prefix changes, so the fence above is vacuous"
        );
    }

    #[test]
    fn injects_mcp_instructions_as_mcp_catalog() {
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            Some("# MCP server instructions\n\n## demo\nUse the demo tools.".to_string()),
            Vec::new(),
            usize::MAX,
            None,
        );
        let entry = manifest
            .entries
            .iter()
            .find(|e| e.source == ContextSourceKind::McpCatalog)
            .expect("MCP instructions entry present");
        assert_eq!(entry.origin, "deepagent.mcp_instructions");
        assert!(entry.content.contains("Use the demo tools."));
        // Dynamic (not cacheable), enrichment-only.
        assert!(!entry.cacheable);
        assert!(!entry.required);
    }

    #[test]
    fn omits_mcp_catalog_when_no_instructions() {
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            None,
            Vec::new(),
            usize::MAX,
            None,
        );
        assert!(!manifest
            .entries
            .iter()
            .any(|e| e.source == ContextSourceKind::McpCatalog));
    }

    #[test]
    fn output_style_block_default_is_none_others_present() {
        use crate::settings::OutputStyle;
        assert!(output_style_prompt_block(OutputStyle::Default).is_none());
        let explanatory = output_style_prompt_block(OutputStyle::Explanatory).unwrap();
        assert!(explanatory.contains("Explanatory"));
        let learning = output_style_prompt_block(OutputStyle::Learning).unwrap();
        assert!(learning.contains("Learning"));
    }

    #[test]
    fn output_style_stays_in_cacheable_prefix_before_boundary() {
        use std::path::Path;
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            output_style_prompt_block(crate::settings::OutputStyle::Explanatory),
            None,
            None,
            None,
            Vec::new(),
            usize::MAX,
            None,
        );
        let system_entry = manifest
            .entries
            .iter()
            .find(|e| e.origin == "deepagent.system_prompt")
            .expect("system entry present");
        assert!(system_entry.cacheable, "static prefix must stay cacheable");
        let style_at = system_entry
            .content
            .find("Output style: Explanatory")
            .expect("style injected");
        let boundary_at = system_entry
            .content
            .find("<<<DYNAMIC>>>")
            .expect("boundary present");
        assert!(
            style_at < boundary_at,
            "output style must sit before the dynamic boundary (cacheable prefix)"
        );
    }

    #[test]
    fn injects_bounded_project_structure_block() {
        // A real temp project so WorkspaceScanner has something to scan.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        // A noise dir that must NOT appear in the structure block.
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::write(root.join("target/debug/junk.o"), "").unwrap();

        let manifest = build_system_manifest(
            root,
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            None,
            Vec::new(),
            usize::MAX,
            None,
        );
        let ws = manifest
            .entries
            .iter()
            .find(|e| e.origin == "deepagent.workspace_structure")
            .expect("workspace structure block present");
        assert!(
            ws.content.contains("# Workspace"),
            "has the workspace header"
        );
        assert!(
            ws.content.contains("main.rs"),
            "file tree lists project files"
        );
        assert!(
            !ws.content.contains("target/"),
            "noise dirs must be skipped from the structure block"
        );
        // Enrichment only: not required, not part of the cacheable prefix.
        assert!(!ws.required);
        assert!(!ws.cacheable);

        // Cache-boundary guard (§7.1): the structure block must render in the
        // DYNAMIC section (after `<<<DYNAMIC>>>`), never in the cacheable
        // static prefix — otherwise a project's changing file tree would bust
        // the prompt-cache hit for the whole stable prefix.
        let rendered = manifest.render();
        let boundary_at = rendered
            .find("<<<DYNAMIC>>>")
            .expect("dynamic boundary present in rendered prompt");
        let ws_at = rendered
            .find("# Workspace")
            .expect("workspace block present in rendered prompt");
        assert!(
            ws_at > boundary_at,
            "project-structure block must sit AFTER the dynamic boundary (not in the cacheable prefix)"
        );
    }

    /// Real-model end-to-end (no mock): proves the injected project-structure
    /// block actually reaches DeepSeek and the model can answer a
    /// layout question it could ONLY know from that block. Reads the key from
    /// `DEEPSEEK_API_KEY` or the desktop keychain; skips cleanly if absent. Run:
    /// `cargo test -p deepagent-app-core --features web,runtimes,keychain --
    /// --ignored real_deepseek_project_structure --nocapture`.
    #[cfg(feature = "keychain")]
    #[tokio::test]
    #[ignore = "hits the real DeepSeek API; run explicitly with --ignored"]
    async fn real_deepseek_sees_injected_project_structure() {
        use crate::secret_store::{KeychainStore, SecretStore};
        use deepagent_models::chat::ResponseRequest;
        use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport};
        use std::sync::Arc;

        let key = std::env::var("DEEPSEEK_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                KeychainStore::new(crate::secret_store::KEYCHAIN_SERVICE)
                    .get("deepseek_api_key")
                    .ok()
                    .flatten()
            });
        let Some(key) = key else {
            eprintln!("[skip] no DeepSeek key in env or keychain");
            return;
        };
        eprintln!("[real-model] key resolved (len={})", key.len());

        // A temp project with a distinctive filename the model can only learn
        // from the injected structure block.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        std::fs::write(root.join("src/zqx_marker_widget.rs"), "// marker\n").unwrap();

        let system_prompt = build_system_prompt(root);
        assert!(
            system_prompt.contains("zqx_marker_widget.rs"),
            "structure block must carry the marker file into the system prompt"
        );

        let client = Arc::new(ModelClient::new(
            Arc::new(ReqwestTransport::new()),
            ModelConfig::deepseek(key),
        ));
        let request = ResponseRequest::with_instructions_and_user_input(
            "deepseek-chat".to_string(),
            system_prompt,
            "Using ONLY the workspace/project-structure information already in your \
             context (do not call any tools), is there a source file whose name contains \
             `zqx_marker_widget`? Answer strictly `YES` or `NO` on the first line.",
        )
        .with_temperature(0.0)
        .with_max_output_tokens(200);
        let response = client.stream_response(request).await.expect("live call");
        let answer = response.output_text_projection();
        eprintln!("[real-model] answer: {answer}");
        assert!(
            answer.to_ascii_uppercase().contains("YES"),
            "model must confirm the marker file from the injected structure; got: {answer}"
        );
    }

    /// S1-3: dynamic context blocks (MCP instructions, skill catalog) over the
    /// prompt budget must be dropped, but the required system/edge blocks are
    /// always kept. This is the safety net behind the MCP-instructions delta:
    /// even if a single server is verbose, the assembled manifest can no longer
    /// blow past the prompt allowance.
    #[test]
    fn drops_optional_dynamic_blocks_but_keeps_required_system() {
        let big_mcp = "# MCP server instructions\n\n## verbose\n".to_string()
            + &"Repeat this instruction. ".repeat(300);
        let big_skill =
            "<system-reminder>\n<available-skills>\n</available-skills>\n</system-reminder>"
                .to_string()
                + &" skill".repeat(300);

        // A small budget that the dynamic blocks alone overshoot by far. The
        // required System / RuntimeEnvironment / PermissionContext entries must
        // survive; the optional McpCatalog / SkillCatalog entries must drop.
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            Some(big_mcp),
            vec![big_skill],
            120,
            None,
        );
        let sources = manifest
            .entries
            .iter()
            .map(|entry| entry.source)
            .collect::<Vec<_>>();
        assert!(sources.contains(&ContextSourceKind::System), "system kept");
        assert!(
            sources.contains(&ContextSourceKind::RuntimeEnvironment),
            "runtime env kept"
        );
        assert!(
            sources.contains(&ContextSourceKind::PermissionContext),
            "permission block kept (required)"
        );
        assert!(
            !sources.contains(&ContextSourceKind::McpCatalog),
            "verbose MCP instructions dropped under budget"
        );
        assert!(
            !sources.contains(&ContextSourceKind::SkillCatalog),
            "verbose skill catalog dropped under budget"
        );
        // The dropped origins are recorded so the run log can explain WHY a
        // block is missing (assembler.rs `dropped_origins` field).
        assert!(
            manifest
                .dropped_origins
                .contains(&"deepagent.mcp_instructions".to_string()),
            "dropped_origins must name the MCP block"
        );
    }

    /// The same inputs with an unlimited budget keep every dynamic block — the
    /// delta is purely budget-driven, not a lossy default.
    #[test]
    fn keeps_dynamic_blocks_when_budget_fits() {
        let manifest = build_system_manifest(
            Path::new("/work/proj"),
            SandboxMode::WorkspaceWrite,
            None,
            None,
            None,
            Some("# MCP server instructions\n\n## demo\nUse demo.".to_string()),
            vec!["<system-reminder>\n<available-skills />\n</system-reminder>".to_string()],
            usize::MAX,
            None,
        );
        assert!(manifest
            .entries
            .iter()
            .any(|e| e.source == ContextSourceKind::McpCatalog));
        assert!(manifest
            .entries
            .iter()
            .any(|e| e.source == ContextSourceKind::SkillCatalog));
        assert!(manifest.dropped_origins.is_empty());
    }

    #[test]
    fn workspace_scan_treats_read_ask_and_deny_as_not_visible() {
        let denied = PermissionRules::new([], [], ["Read".to_string()]);
        let asked = PermissionRules::new([], ["read_file".to_string()], []);
        let allowed = PermissionRules::new(["Read".to_string()], [], []);

        assert!(!workspace_scan_allowed(Some(&denied)));
        assert!(!workspace_scan_allowed(Some(&asked)));
        assert!(workspace_scan_allowed(Some(&allowed)));
        assert!(workspace_scan_allowed(None));
    }

    #[test]
    fn git_context_manifest_reuses_snapshot_until_explicit_invalidation() {
        // Other parallel tests deliberately execute arbitrary commands, which
        // invalidate every workspace. Check TTL retention in its own process.
        const CHILD: &str = "DEEPAGENT_GIT_CACHE_MANIFEST_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["system_context::tests::git_context_manifest_reuses_snapshot_until_explicit_invalidation", "--exact", "--nocapture"])
                .env(CHILD, "1").output().unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(root)
            .status()
            .unwrap()
            .success());
        let manifest = || {
            build_system_manifest(
                root,
                SandboxMode::WorkspaceWrite,
                None,
                None,
                None,
                None,
                Vec::new(),
                usize::MAX,
                None,
            )
            .entries
            .into_iter()
            .find(|entry| entry.source == ContextSourceKind::GitContext)
            .unwrap()
            .content
        };
        let original = manifest();
        std::fs::write(root.join("external.txt"), "fixture").unwrap();
        assert_eq!(
            manifest(),
            original,
            "external edit unexpectedly bypassed the TTL"
        );
        deepagent_workspace::invalidate_git_context(root);
        assert!(manifest().contains("external.txt"));
    }
}
