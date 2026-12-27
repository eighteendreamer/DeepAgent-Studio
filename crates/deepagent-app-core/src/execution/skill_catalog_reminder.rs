//! Skill-catalog reminder injection — channel A of the auto-activation
//! design (`.kiro/specs/skill-marketplace/design.md` §Auto-Activation §通道 A).
//!
//! At the start of every chat turn the runtime asks
//! [`SkillCatalogSendState::next_delta`] for the catalog block to attach to
//! the system prompt. Every call renders a preview of the current visible registry
//! (every skill not carrying `disable-model-invocation: true`) so a stateless
//! provider always receives the same budgeted preview on continuation. The state
//! still records the listed count for diagnostics and reset compatibility.
//!
//! Callers that mutate the registry (`reload_skills`, install / uninstall,
//! marketplace install) may clear the per-session state via
//! [`ChatService::reset_sent_skills`][crate::chat_service::ChatService::reset_sent_skills]
//! / [`reset_all_sent_skills`][crate::chat_service::ChatService::reset_all_sent_skills]
//! for diagnostics; rendering itself always reads the current registry.
//!
//! Master-disable rules (R5.8 / R10.5):
//! - `settings.skill_catalog_enabled == false` → return `None` unconditionally.
//! - `settings.skill_catalog_char_budget == 0` → treated as disabled.
//!
//! Empty registry (R5.9): if no visible skills are registered (or every
//! visible skill is `disable_model_invocation = true`), nothing is injected.
//!
//! Rendering strategy:
//! Every call uses
//! [`SkillRegistry::catalog_preview`][deepagent_skills::SkillRegistry::catalog_preview]
//! against the live registry. This keeps the model-visible content aligned
//! with the current registry and avoids relying on a process-local send-once
//! marker that a stateless continuation cannot replay.

use deepagent_skills::SkillRegistry;

use crate::settings::AppSettings;

/// Per-session catalog render state for the `<available-skills>` reminder.
///
/// One instance per `(session_id, ChatService)` pair, owned by the chat
/// service's session-keyed map. Mutated each turn by
/// [`SkillCatalogSendState::next_delta`].
#[derive(Debug, Default, Clone)]
pub struct SkillCatalogSendState {
    /// Number of ids in the last preview. Kept for
    /// diagnostics and reset compatibility; it does not suppress content.
    listed: usize,
}

impl SkillCatalogSendState {
    /// Fresh state with no skills marked as sent.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the previous count. The next [`Self::next_delta`]
    /// call still renders the current preview. Called from
    /// [`ChatService::reset_sent_skills`][crate::chat_service::ChatService::reset_sent_skills]
    /// when the skill set materially changes (install, uninstall, reload,
    /// marketplace install).
    pub fn reset(&mut self) {
        self.listed = 0;
    }

    /// Number of ids in the last preview.
    pub fn sent_count(&self) -> usize {
        self.listed
    }

    /// Compute the budgeted current catalog reminder block to inject for this
    /// turn — or `None` when no visible skills are available.
    ///
    /// On success returns a fully-formatted `<available-skills>` block
    /// (already including the envelope tags rendered by
    /// [`SkillRegistry::catalog_preview`]); the caller is responsible for
    /// any outer system-reminder wrapping and for splicing it into the
    /// system prompt.
    ///
    /// Mutates `self` to remember the listed count. The returned
    /// block is independent of that marker so every stateless continuation
    /// gets the same current catalog content.
    pub fn next_delta(
        &mut self,
        registry: &SkillRegistry,
        settings: &AppSettings,
    ) -> Option<String> {
        self.listed = 0;
        if !settings.skill_catalog_enabled {
            return None;
        }
        let (block, listed) = registry.catalog_preview(settings.skill_catalog_char_budget);
        self.listed = listed;
        (!block.is_empty()).then_some(block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PermissionPresetVisibility;
    use deepagent_skills::{frontmatter, Skill, SkillOrigin, SkillRegistry};

    /// Build an [`AppSettings`] preconfigured for catalog-on with the default
    /// budget. Tests that want a different budget / disabled state mutate
    /// the returned struct. Mirrors the field shape produced by
    /// `SettingsService::initialize` so any future field added to
    /// [`AppSettings`] surfaces as a compile error here, forcing the test
    /// helper to keep up.
    fn settings_default() -> AppSettings {
        AppSettings {
            approval_policy: crate::settings::ApprovalPolicy::default(),
            approval_prompt: crate::settings::ApprovalPrompt::default(),
            sandbox_mode: crate::settings::SandboxMode::default(),
            terminal_shell: crate::settings::TerminalShell::default(),
            composer: Default::default(),
            git: Default::default(),
            permission_rules: deepagent_hooks::PermissionRules::default(),
            browser: Default::default(),
            browser_policy_v1: None,
            hooks_json: String::new(),
            responses: crate::settings::ResponsesApiSettings::default(),
            verification_policy: crate::settings::VerificationPolicy::default(),
            web_search: crate::settings::WebSearchSettings::default(),
            tool_search_mode: crate::settings::SettingsService::DEFAULT_TOOL_SEARCH_MODE,
            tool_search_auto_threshold_chars: None,
            skill_catalog_enabled: true,
            workspace_tools_enabled: true,
            skill_catalog_char_budget: 8000,
            skill_install_ai_review_enabled: true,
            skill_install_ai_review_model: None,
            permission_preset_visibility: PermissionPresetVisibility::default(),
            welcome_name: String::new(),
            personalization: Default::default(),
            conversation_memory_reset_at: None,
            autocompact_reserve_tokens: None,
            context_headroom_tokens: None,
            output_style: crate::settings::OutputStyle::default(),
            execution_features: crate::settings::ExecutionFeatures::default(),
            language: String::new(),
        }
    }

    /// Build a skill with a description and the requested origin. Triggers
    /// fall out of the description automatically (irrelevant to these tests).
    fn skill(id: &str, name: &str, desc: &str, origin: SkillOrigin) -> Skill {
        let fm = frontmatter::parse(&format!(
            "---\nname: {name}\ndescription: \"{desc}\"\n---\nbody"
        ));
        Skill::from_frontmatter(id, &fm, origin).expect("valid frontmatter")
    }

    /// Build a skill carrying `disable-model-invocation: true`.
    fn hidden_skill(id: &str, name: &str, desc: &str, origin: SkillOrigin) -> Skill {
        let fm = frontmatter::parse(&format!(
            "---\nname: {name}\ndescription: \"{desc}\"\ndisable-model-invocation: true\n---\nbody"
        ));
        Skill::from_frontmatter(id, &fm, origin).expect("valid frontmatter")
    }

    #[tokio::test]
    async fn p41_omitted_skills_remain_discoverable_on_continuation() {
        use deepagent_tools::Tool;
        use std::sync::Arc;
        let mut reg = SkillRegistry::new();
        reg.register(skill(
            "core",
            "Core",
            "Always available",
            SkillOrigin::BuiltIn,
        ));
        for i in 0..100 {
            reg.register(skill(
                &format!("report-{i:03}"),
                "Report",
                "daily summary",
                SkillOrigin::Workspace,
            ));
        }
        reg.register(hidden_skill(
            "hidden",
            "Hidden",
            "daily summary",
            SkillOrigin::User,
        ));
        let mut state = SkillCatalogSendState::new();
        let mut settings = settings_default();
        settings.skill_catalog_char_budget = 300;
        let block = state.next_delta(&reg, &settings).unwrap();
        assert_eq!(Some(&block), state.next_delta(&reg, &settings).as_ref());
        assert!(block.contains("skill_search") && block.contains("- core:"));
        assert!(!block.contains("report-") && !block.contains("hidden"));
        assert_eq!(state.sent_count(), 1);
        let owner = Arc::new(deepagent_builtins::SkillTool::new(Arc::new(reg)));
        let search = owner.search_tool();
        let page = search
            .invoke(serde_json::json!({"offset":100}))
            .await
            .unwrap();
        assert_eq!(page.value["matches"][0]["id"], "report-099");
        assert!(page.value["next_offset"].is_null());
        let result = owner
            .invoke(serde_json::json!({"id":"report-099"}))
            .await
            .unwrap();
        assert!(result.ok);
    }

    #[test]
    fn first_call_sends_all_visible_skills() {
        // Validates: Requirements R5.1, R5.5.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha skill", SkillOrigin::User));
        reg.register(skill("b", "B", "bravo skill", SkillOrigin::User));
        reg.register(skill("c", "C", "charlie skill", SkillOrigin::Installed));

        let mut state = SkillCatalogSendState::new();
        let out = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(out.contains("<available-skills>"));
        assert!(out.contains("- a:"), "first turn should announce id 'a'");
        assert!(out.contains("- b:"), "first turn should announce id 'b'");
        assert!(out.contains("- c:"), "first turn should announce id 'c'");
        assert_eq!(state.sent_count(), 3);
    }

    #[test]
    fn second_call_repeats_current_catalog_for_stateless_continuation() {
        // A stateless model request must receive the complete current catalog,
        // even when the process-local registry has not changed.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha skill", SkillOrigin::User));
        reg.register(skill("b", "B", "bravo skill", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let _first = state.next_delta(&reg, &settings_default()).unwrap();
        let second = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(second.contains("- a:"));
        assert!(second.contains("- b:"));
        assert_eq!(state.sent_count(), 2);
    }

    #[test]
    fn after_install_renders_complete_current_catalog() {
        // A newly installed skill and the existing skills must all remain
        // visible in the next stateless request.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha skill", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let first = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(first.contains("- a:"));

        // Install a new skill mid-session.
        reg.register(skill("b", "B", "bravo skill", SkillOrigin::Installed));

        let current = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(
            current.contains("- a:"),
            "existing id 'a' must remain visible"
        );
        assert!(
            current.contains("- b:"),
            "current catalog must include new id 'b'"
        );
        assert_eq!(state.sent_count(), 2);

        let third = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(third.contains("- a:"));
        assert!(third.contains("- b:"));
    }

    #[test]
    fn reset_re_announces_full_catalog() {
        // Validates: Requirements R5.6 (reload triggers re-announce).
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha skill", SkillOrigin::User));
        reg.register(skill("b", "B", "bravo skill", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let _first = state.next_delta(&reg, &settings_default()).unwrap();
        assert_eq!(state.sent_count(), 2);

        state.reset();
        assert_eq!(state.sent_count(), 0);

        let after_reset = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(after_reset.contains("- a:"));
        assert!(after_reset.contains("- b:"));
    }

    #[test]
    fn skips_when_master_switch_disabled() {
        // Validates: Requirements R5.8.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let mut settings = settings_default();
        settings.skill_catalog_enabled = false;

        assert!(state.next_delta(&reg, &settings).is_none());
        // And we did NOT mark anything sent — flipping the switch back on
        // should still announce the full catalog.
        assert_eq!(state.sent_count(), 0);
    }

    #[test]
    fn skips_when_budget_is_zero() {
        // Validates: Requirements R10.5.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let mut settings = settings_default();
        settings.skill_catalog_char_budget = 0;

        assert!(state.next_delta(&reg, &settings).is_none());
        assert_eq!(state.sent_count(), 0);
    }

    #[test]
    fn skips_when_registry_empty() {
        // Validates: Requirements R5.9.
        let reg = SkillRegistry::new();
        let mut state = SkillCatalogSendState::new();
        assert!(state.next_delta(&reg, &settings_default()).is_none());
    }

    #[test]
    fn filters_disable_model_invocation_skills() {
        // Validates: Requirements R5.7.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "visible alpha", SkillOrigin::User));
        reg.register(hidden_skill(
            "secret",
            "Secret",
            "user-only skill",
            SkillOrigin::User,
        ));
        reg.register(skill("b", "B", "visible bravo", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let out = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(out.contains("- a:"));
        assert!(out.contains("- b:"));
        assert!(
            !out.contains("- secret:"),
            "disable_model_invocation skill must not appear in catalog"
        );
        // Hidden id is also NOT marked sent — toggling its flag off later
        // should announce it. This is consistent with `formatted_catalog`'s
        // visibility filter.
        assert_eq!(state.sent_count(), 2);
    }

    #[test]
    fn registry_with_only_hidden_skills_emits_nothing() {
        // Validates: Requirements R5.7, R5.9.
        let mut reg = SkillRegistry::new();
        reg.register(hidden_skill(
            "h1",
            "Hidden 1",
            "user-only",
            SkillOrigin::User,
        ));
        reg.register(hidden_skill(
            "h2",
            "Hidden 2",
            "user-only",
            SkillOrigin::User,
        ));

        let mut state = SkillCatalogSendState::new();
        assert!(state.next_delta(&reg, &settings_default()).is_none());
    }

    #[test]
    fn uninstall_followed_by_reset_re_announces_remaining() {
        // Belt-and-braces: after a skill is uninstalled the per-session state
        // should be reset (the chat service does this via
        // `reset_sent_skills`). Once reset, the next render announces only
        // the surviving ids. This test exercises that flow without going
        // through the chat service.
        let mut reg = SkillRegistry::new();
        reg.register(skill("a", "A", "alpha", SkillOrigin::User));
        reg.register(skill("b", "B", "bravo", SkillOrigin::User));

        let mut state = SkillCatalogSendState::new();
        let _first = state.next_delta(&reg, &settings_default()).unwrap();
        assert_eq!(state.sent_count(), 2);

        // Simulate an uninstall + reset.
        reg.unregister("b");
        state.reset();

        let out = state.next_delta(&reg, &settings_default()).unwrap();
        assert!(out.contains("- a:"));
        assert!(!out.contains("- b:"));
        assert_eq!(state.sent_count(), 1);
    }
}
