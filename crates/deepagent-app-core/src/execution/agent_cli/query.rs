//! Read-only selection over the persisted catalog. No discovery, enable or execution side effects.
use deepagent_persistence::agent_cli_store::AgentCliStore;
use serde::{Deserialize, Serialize};

use super::*;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    #[default]
    Search,
    Inspect,
    Plan,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    #[serde(default)]
    action: Action,
    #[serde(default)]
    query: String,
    cli_id: Option<String>,
    #[serde(default)]
    required_capabilities: Vec<String>,
    #[serde(default)]
    include_disabled: bool,
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    7
}

impl Query {
    pub(super) fn parse(value: serde_json::Value) -> Result<Self> {
        let query: Self = serde_json::from_value(value).map_err(|error| {
            CoreError::invalid(format!("invalid subagent discovery arguments: {error}"))
        })?;
        if query.query.chars().count() > 512
            || !(1..=20).contains(&query.limit)
            || query.required_capabilities.len() > 16
            || query.required_capabilities.iter().any(|capability| {
                capability.is_empty()
                    || capability.len() > 64
                    || !capability
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            })
            || query.cli_id.as_ref().is_some_and(|id| id.len() > 64)
            || (!matches!(query.action, Action::Search) && query.cli_id.is_none())
        {
            return Err(CoreError::invalid(
                "invalid subagent discovery limits or cli_id",
            ));
        }
        Ok(query)
    }
}

#[derive(Serialize)]
struct Blocker {
    code: &'static str,
    reason: &'static str,
}

#[derive(Serialize)]
struct PlanStep {
    action: &'static str,
    requires_user_choice: bool,
    executable_in_p1: bool,
}

#[derive(Serialize)]
pub(super) struct Candidate {
    id: String,
    name: String,
    description: String,
    protocol: String,
    category: String,
    install_mode: String,
    website: String,
    task_prompt_format: &'static str,
    declared_capabilities: Vec<String>,
    undeclared_capabilities: Vec<String>,
    enabled: bool,
    installation_count: usize,
    version_probe_passed: bool,
    versions: Vec<String>,
    can_execute: bool,
    backend_available: bool,
    management_tool: Option<&'static str>,
    can_request_execution: bool,
    execution_requirements: [&'static str; 5],
    blockers: Vec<Blocker>,
    plan: Vec<PlanStep>,
}

impl Candidate {
    fn gap(&mut self, code: &'static str, reason: &'static str, action: &'static str, user: bool) {
        self.blockers.push(Blocker { code, reason });
        if !self.plan.iter().any(|step| step.action == action) {
            self.plan.push(PlanStep {
                action,
                requires_user_choice: user,
                executable_in_p1: false,
            });
        }
    }
}

#[derive(Serialize)]
pub(super) struct QueryResult {
    schema_version: u8,
    scope: &'static str,
    checked_at: Option<i64>,
    refreshing: bool,
    snapshot_may_be_stale: bool,
    selection_is_authorization: bool,
    recommended_cli: Option<String>,
    total_matches: usize,
    returned_count: usize,
    truncated: bool,
    candidates: Vec<Candidate>,
    alternatives: Vec<Candidate>,
}

fn normalized(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn exact_match(definition: &AgentCliDefinition, query: &str) -> bool {
    [&definition.id, &definition.name, &definition.command]
        .iter()
        .any(|value| normalized(value) == query)
}

fn build_candidate(
    definition: &AgentCliDefinition,
    saved: &deepagent_persistence::agent_cli_store::AgentCliSnapshot,
    state: &DiscoveryState,
    required_capabilities: &[String],
    backend_available: bool,
    management_available: bool,
) -> Candidate {
    let installations: Vec<_> = saved
        .installations
        .iter()
        .filter(|row| row.cli_id == definition.id)
        .collect();
    let detected = installations.iter().any(|row| {
        row.probe_status == "detected"
            && (definition.protocol != "command"
                || !cfg!(windows)
                || launch::is_native_command(std::path::Path::new(&row.path)))
    });
    let preference = saved.enabled.get(&definition.id).copied();
    let missing: Vec<_> = required_capabilities
        .iter()
        .filter(|cap| !definition.declared_capabilities.contains(cap))
        .cloned()
        .collect();
    let capabilities_match = missing.is_empty();
    let mut candidate = Candidate {
        id: definition.id.clone(),
        name: definition.name.clone(),
        description: definition.description.clone(),
        protocol: definition.protocol.clone(),
        category: definition.category.clone(),
        install_mode: definition.install_mode.clone(),
        website: definition.website.clone(),
        task_prompt_format: if definition.protocol == "command" {
            "JSON object: {\"args\":[\"--help\"],\"stdin\":optional_text}. Each argument is literal; no shell. First inspect --help. Do not pass model. Every command requires existing approval; sending email needs explicit user authorization."
        } else {
            "natural_language"
        },
        declared_capabilities: definition.declared_capabilities.clone(),
        undeclared_capabilities: missing,
        enabled: preference.unwrap_or(false),
        installation_count: installations.len(),
        version_probe_passed: detected,
        versions: installations
            .iter()
            .filter_map(|row| row.version.clone())
            .collect(),
        can_execute: false,
        backend_available,
        management_tool: (management_available && definition.install_mode == "managed")
            .then_some("subagent_manage"),
        can_request_execution: backend_available
            && preference == Some(true)
            && detected
            && capabilities_match
            && !state.refreshing
            && !state.managing.contains_key(&definition.id)
            && state.last_error.is_none(),
        execution_requirements: [
            "local",
            "full_access",
            "direct",
            "no_explicit_sandbox",
            "no_custom_permission_rules",
        ],
        blockers: Vec::new(),
        plan: Vec::new(),
    };
    if state.managing.contains_key(&definition.id) {
        candidate.gap(
            "management_in_progress",
            "CLI 安装或卸载进行中",
            "wait_for_management",
            false,
        );
    }
    if state.refreshing {
        candidate.gap(
            "discovery_in_progress",
            "环境探测进行中，当前为上次快照",
            "wait_for_discovery",
            false,
        );
    } else if state.last_error.is_some() {
        candidate.gap(
            "discovery_failed",
            "上次探测失败，当前快照可能过期",
            "refresh_discovery",
            false,
        );
    }
    if saved.checked_at.is_none() && installations.is_empty() {
        candidate.gap(
            "not_scanned",
            "尚未探测本机环境，不能断言未安装",
            "refresh_discovery",
            false,
        );
    } else if installations.is_empty() {
        candidate.gap(
            "not_found",
            "上次探测未发现安装；可定位现有安装或规划安装",
            "locate_or_install",
            false,
        );
    } else if !detected {
        candidate.gap(
            "version_probe_failed",
            "已发现安装，但版本探测失败；先检查运行环境",
            "repair_environment_and_refresh",
            false,
        );
    }
    if !candidate.enabled {
        candidate.gap(
            if preference == Some(false) {
                "explicitly_disabled"
            } else {
                "not_enabled"
            },
            "该 CLI 未启用；查询不会更改用户选择",
            "request_user_enable",
            true,
        );
    }
    if !candidate.undeclared_capabilities.is_empty() {
        candidate.gap(
            "capability_unverified",
            "目录未声明所需能力，不能视为支持或不支持",
            "verify_capabilities",
            false,
        );
    }
    if !backend_available {
        candidate.gap(
            "backend_not_integrated",
            "该 CLI 的执行适配器尚未接入",
            "integrate_backend",
            false,
        );
    }
    if definition.protocol != "command"
        || matches!(
            definition.category.as_str(),
            "mail" | "cloud" | "development"
        )
    {
        candidate.gap(
            "authentication_unverified",
            "版本探测不能证明登录或账户配置可用",
            "verify_authentication",
            false,
        );
    }
    candidate.gap(
        "execution_permissions_unverified",
        "执行仍须经过现有权限、审批和沙箱检查",
        "check_execution_permissions",
        false,
    );
    candidate
}

impl AgentCliService {
    pub(super) fn query(&self, query: Query) -> Result<QueryResult> {
        if !self.is_active() {
            return Err(CoreError::invalid("子代理管理插件未启用"));
        }
        let saved = AgentCliStore::new(&self.db).snapshot()?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !self.is_active() {
            return Err(CoreError::invalid("子代理管理插件未启用"));
        }
        if query
            .cli_id
            .as_ref()
            .is_some_and(|id| !self.catalog.iter().any(|d| &d.id == id))
        {
            return Err(CoreError::invalid("unknown agent CLI"));
        }
        let normalized_query = normalized(query.query.trim());
        let exact = !normalized_query.is_empty()
            && self
                .catalog
                .iter()
                .any(|d| exact_match(d, &normalized_query));
        let terms: Vec<_> = query
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let mut ranked = Vec::new();
        for definition in &self.catalog {
            if query.cli_id.as_ref().is_some_and(|id| &definition.id != id) {
                continue;
            }
            let haystack = format!(
                "{} {} {} {} {} {} {}",
                definition.id,
                definition.name,
                definition.command,
                definition.description,
                definition.keywords.join(" "),
                definition.declared_capabilities.join(" "),
                definition.category
            )
            .to_lowercase();
            let score = terms
                .iter()
                .filter(|term| haystack.contains(term.as_str()))
                .count();
            if query.cli_id.is_none()
                && ((exact && !exact_match(definition, &normalized_query))
                    || (!exact && !terms.is_empty() && score == 0))
            {
                continue;
            }
            let candidate = build_candidate(
                definition,
                &saved,
                &state,
                &query.required_capabilities,
                self.backend_available(&definition.id),
                self.management.is_some(),
            );
            ranked.push((score, candidate));
        }
        // Requirements take precedence over enablement. Never invent vendor quality rankings.
        ranked.sort_by(|(a_score, a), (b_score, b)| {
            a.undeclared_capabilities
                .len()
                .cmp(&b.undeclared_capabilities.len())
                .then_with(|| b.enabled.cmp(&a.enabled))
                .then_with(|| b.version_probe_passed.cmp(&a.version_probe_passed))
                .then_with(|| b.installation_count.cmp(&a.installation_count))
                .then_with(|| b_score.cmp(a_score))
                .then_with(|| a.id.cmp(&b.id))
        });
        let total_matches = ranked.len();
        let has_candidates = ranked
            .iter()
            .any(|(_, c)| c.enabled && c.undeclared_capabilities.is_empty());
        let recommended_cli = (!state.refreshing && state.last_error.is_none())
            .then(|| {
                ranked
                    .iter()
                    .find(|(_, c)| {
                        c.enabled && c.version_probe_passed && c.undeclared_capabilities.is_empty()
                    })
                    .map(|(_, c)| c.id.clone())
            })
            .flatten();
        let mut candidates = Vec::new();
        let mut alternatives = Vec::new();
        let mut available = 0;
        for (_, candidate) in ranked {
            let preferred = candidate.enabled && candidate.undeclared_capabilities.is_empty();
            if !preferred && has_candidates && !query.include_disabled {
                continue;
            }
            available += 1;
            if candidates.len() + alternatives.len() >= query.limit {
                continue;
            }
            if preferred {
                candidates.push(candidate);
            } else {
                alternatives.push(candidate);
            }
        }
        let returned_count = candidates.len() + alternatives.len();
        Ok(QueryResult {
            schema_version: 1,
            scope: "local_machine",
            checked_at: saved.checked_at,
            refreshing: state.refreshing,
            snapshot_may_be_stale: state.refreshing || state.last_error.is_some(),
            selection_is_authorization: false,
            recommended_cli,
            total_matches,
            returned_count,
            truncated: available > returned_count,
            candidates,
            alternatives,
        })
    }
}
