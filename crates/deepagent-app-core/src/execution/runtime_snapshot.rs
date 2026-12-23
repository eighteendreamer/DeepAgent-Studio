//! Split the existing manifest; persist updates through the existing Session.
//! Snapshot replacement wording/versioning is a local contract, not a claim
//! that a provider automatically replaces historical system messages.

use std::collections::BTreeMap;

use deepagent_core::response_item::ResponseItem;
use deepagent_core::runtime_snapshot::{latest_snapshot, RuntimeSnapshot};
use deepagent_core::{CoreError, Result};
use sha2::{Digest, Sha256};

#[cfg(all(test, feature = "web"))]
#[allow(dead_code)]
#[path = "../../deepagent-models/tests/support/sse_http_fixture.rs"]
mod cache_http_fixture;

pub(crate) struct SnapshotPlan {
    pub instructions: String,
    pub update: Option<ResponseItem>,
    pub restarted: bool,
}

// Only this host section carries the current collaboration rules. Ordinary
// user goals and live continuation feedback never enter this baseline.
const COLLABORATION_MODE_SECTION: &str = "deepagent.collaboration_mode";
const PLAN_RULES: &str = concat!(
    "Plan mode is active. Inspect the workspace with read-only tools. Do not implement changes, ",
    "even if wording in the conversation asks you to start implementation. ",
    "Resolve facts through inspection; use ask_user_question for important decisions that cannot be inferred. ",
    "Reply normally while discussing the task. When the plan is ready for review, make the entire ",
    "final reply one <proposed_plan> Markdown block, closed by </proposed_plan>. Include the objective, ",
    "ordered steps, and how to verify them. Wait for the user to confirm in the app."
);
const EXECUTION_RULES: &str = "Execution mode is active. Earlier Plan mode instructions are historical. Follow the user's current request under the usual tool permissions and approval rules.";

impl SnapshotPlan {
    pub fn persist<C: deepagent_core::clock::Clock>(
        &self,
        session: &mut deepagent_session::Session<'_, C>,
    ) -> Result<()> {
        if let Some(item) = &self.update {
            session.append_host_context(item.clone())?;
            tracing::info!(session_id = %session.id(), cache_series_restarted = self.restarted,
                "committed versioned runtime context snapshot");
        }
        Ok(())
    }

    pub fn from_manifest(
        manifest: &deepagent_context::ContextManifest,
        rendered: &str,
        history: &[ResponseItem],
        planning: bool,
    ) -> Result<Self> {
        let boundary = crate::system_context::SYSTEM_PROMPT_DYNAMIC_BOUNDARY;
        let Some((stable, _)) = rendered.split_once(boundary) else {
            // Other callers of this builder may supply a legacy, unsplit
            // manifest. Keep their rules intact while still sending the mode.
            return Self::from_sections(rendered.into(), BTreeMap::new(), history, planning);
        };
        let mut instructions = stable.to_owned();
        let mut sections = BTreeMap::new();
        for entry in &manifest.entries {
            // Preferences are current user instructions, not historical context.
            // Keeping them out of snapshots also prevents edited text from replaying.
            if entry.origin == crate::system_context::CUSTOM_INSTRUCTIONS_ORIGIN {
                instructions.push_str("\n\n<user-instructions>\n");
                instructions.push_str(entry.content.trim());
                instructions.push_str("\n</user-instructions>");
                continue;
            }
            let content = if entry.source == deepagent_context::ContextSourceKind::System {
                entry
                    .content
                    .split_once(boundary)
                    .map_or("", |(_, tail)| tail)
            } else {
                &entry.content
            }
            .trim();
            if !content.is_empty() {
                sections
                    .entry(entry.origin.clone())
                    .and_modify(|body: &mut String| {
                        body.push_str("\n\n");
                        body.push_str(content);
                    })
                    .or_insert_with(|| content.to_owned());
            }
        }
        Self::from_sections(instructions, sections, history, planning)
    }

    fn from_sections(
        instructions: String,
        mut sections: BTreeMap<String, String>,
        history: &[ResponseItem],
        planning: bool,
    ) -> Result<Self> {
        Self::validate_history(history)?;
        sections.insert(
            COLLABORATION_MODE_SECTION.into(),
            if planning {
                PLAN_RULES
            } else {
                EXECUTION_RULES
            }
            .into(),
        );
        let hash = format!("{:x}", Sha256::digest(instructions.as_bytes()));
        let latest = latest_snapshot(history).map(|(_, item)| item);
        let restarted = latest
            .as_ref()
            .is_some_and(|item| item.stable_rules_sha256 != hash);
        let baseline = if restarted {
            None
        } else {
            deepagent_core::runtime_snapshot::latest_sections(history)
        };
        let full = baseline.is_none();
        let mut changes = BTreeMap::new();
        if let Some((_, old)) = baseline {
            for name in old.keys().filter(|name| !sections.contains_key(*name)) {
                changes.insert(name.clone(), None);
            }
            for (name, content) in sections {
                if old.get(&name) != Some(&content) {
                    changes.insert(name, Some(content));
                }
            }
        } else {
            changes.extend(
                sections
                    .into_iter()
                    .map(|(name, content)| (name, Some(content))),
            );
        }
        let update = if full || !changes.is_empty() {
            let last_series = latest.as_ref().map_or(1, |item| item.series);
            let series = if restarted {
                last_series.checked_add(1)
            } else {
                Some(last_series)
            }
            .ok_or_else(|| CoreError::invalid("runtime snapshot series overflow"))?;
            let revision = if restarted {
                Some(1)
            } else {
                latest
                    .as_ref()
                    .map_or(Some(1), |item| item.revision.checked_add(1))
            }
            .ok_or_else(|| CoreError::invalid("runtime snapshot revision overflow"))?;
            Some(
                RuntimeSnapshot {
                    version: 2,
                    series,
                    revision,
                    stable_rules_sha256: hash,
                    context: String::new(),
                }
                .with_sections(full, changes)
                .to_item(),
            )
        } else {
            None
        };
        Ok(Self {
            instructions,
            update,
            restarted,
        })
    }

    fn validate_history(history: &[ResponseItem]) -> Result<()> {
        if history.iter().any(|item| {
            RuntimeSnapshot::has_envelope_marker(item) && RuntimeSnapshot::from_item(item).is_none()
        }) {
            return Err(CoreError::invalid(
                "session contains an unsupported or malformed runtime context snapshot",
            ));
        }
        Ok(())
    }

    pub fn new(manifest: &str, history: &[ResponseItem]) -> Result<Self> {
        Self::validate_history(history)?;
        let Some((stable, dynamic)) =
            manifest.split_once(crate::system_context::SYSTEM_PROMPT_DYNAMIC_BOUNDARY)
        else {
            return Ok(Self {
                instructions: manifest.into(),
                update: None,
                restarted: false,
            });
        };
        let hash = format!("{:x}", Sha256::digest(stable.as_bytes()));
        let previous = latest_snapshot(history).map(|(_, snapshot)| snapshot);
        let restarted = previous
            .as_ref()
            .is_some_and(|s| s.stable_rules_sha256 != hash);
        let update = match previous {
            Some(s) if !restarted && s.context == dynamic => None,
            previous => {
                let (series, revision) = match previous {
                    Some(s) if restarted => (s.series.checked_add(1), Some(1)),
                    Some(s) => (Some(s.series), s.revision.checked_add(1)),
                    None => (Some(1), Some(1)),
                };
                Some(
                    RuntimeSnapshot {
                        version: 1,
                        series: series.ok_or_else(|| {
                            CoreError::invalid("runtime snapshot series overflow")
                        })?,
                        revision: revision.ok_or_else(|| {
                            CoreError::invalid("runtime snapshot revision overflow")
                        })?,
                        stable_rules_sha256: hash,
                        context: dynamic.into(),
                    }
                    .to_item(),
                )
            }
        };
        Ok(Self {
            instructions: stable.into(),
            update,
            restarted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(stable: &str, dynamic: &str) -> String {
        format!(
            "{stable}{}{dynamic}",
            crate::system_context::SYSTEM_PROMPT_DYNAMIC_BOUNDARY
        )
    }

    #[test]
    fn changed_manifest_sections_append_only_the_delta_and_compact_to_a_full_baseline() {
        use deepagent_context::{ContextAssembler, ContextSourceKind, HeuristicTokenizer};
        let manifest = |git: &str| {
            ContextAssembler::new(std::path::Path::new("."))
                .with_user_home(None)
                .push(ContextSourceKind::GitContext, "git", 10, false, true, git)
                .push(
                    ContextSourceKind::ToolCatalog,
                    "tools",
                    10,
                    false,
                    true,
                    "unchanged catalog",
                )
                .assemble(&HeuristicTokenizer::new(), 100_000)
        };
        // Use the same boundary as production; assembler source entries are never split by their text.
        let text = |m: &deepagent_context::ContextManifest| manifest_text(m);
        fn manifest_text(m: &deepagent_context::ContextManifest) -> String {
            format!(
                "rules{}\n\n{}",
                crate::system_context::SYSTEM_PROMPT_DYNAMIC_BOUNDARY,
                m.render()
            )
        }
        let mut history = vec![SnapshotPlan::from_manifest(
            &manifest("clean"),
            &text(&manifest("clean")),
            &[],
            false,
        )
        .unwrap()
        .update
        .unwrap()];
        let changed = SnapshotPlan::from_manifest(
            &manifest("modified"),
            &text(&manifest("modified")),
            &history,
            false,
        )
        .unwrap()
        .update
        .unwrap();
        let delta = RuntimeSnapshot::from_item(&changed).unwrap();
        assert!(delta.context.contains("modified"));
        assert!(!delta.context.contains("unchanged catalog"));
        history.push(changed);
        let mut compacted = Vec::new();
        deepagent_core::runtime_snapshot::retain_latest_snapshot(&history, &mut compacted);
        let full = latest_snapshot(&compacted).unwrap().1;
        assert!(full.context.contains("modified"));
        assert!(full.context.contains("unchanged catalog"));
        assert!(SnapshotPlan::from_manifest(
            &manifest("modified"),
            &text(&manifest("modified")),
            &compacted,
            false,
        )
        .unwrap()
        .update
        .is_none());
        let mut removed = manifest("modified");
        removed.entries.retain(|entry| entry.origin != "git");
        let deleted = SnapshotPlan::from_manifest(&removed, &text(&removed), &compacted, false)
            .unwrap()
            .update
            .unwrap();
        assert!(RuntimeSnapshot::from_item(&deleted)
            .unwrap()
            .context
            .contains("null"));
    }

    #[test]
    fn collaboration_mode_survives_compaction_and_explicitly_replaces_old_rules() {
        let build = |planning, history: &[ResponseItem]| {
            SnapshotPlan::from_sections(
                "stable instructions".into(),
                BTreeMap::from([("workspace".into(), "workspace context".into())]),
                history,
                planning,
            )
            .unwrap()
        };
        let mut history = Vec::new();
        for planning in [false, true, false, true] {
            let next = build(planning, &history);
            assert_eq!(next.instructions, "stable instructions");
            assert!(!next.restarted);
            let item = next
                .update
                .expect("mode transition is visible to the model");
            let update = RuntimeSnapshot::from_item(&item).unwrap();
            if !history.is_empty() {
                assert!(!update.context.contains("workspace context"));
            }
            history.push(item);
            assert!(build(planning, &history).update.is_none());
        }

        let mut compacted = Vec::new();
        deepagent_core::runtime_snapshot::retain_latest_snapshot(&history, &mut compacted);
        assert_eq!(compacted.len(), 1);
        let (_, sections) = deepagent_core::runtime_snapshot::latest_sections(&compacted).unwrap();
        assert_eq!(sections[COLLABORATION_MODE_SECTION], PLAN_RULES);
        assert!(build(true, &compacted).update.is_none());
        let exit = build(false, &compacted).update.unwrap();
        compacted.push(exit);
        let mut recovered = Vec::new();
        deepagent_core::runtime_snapshot::retain_latest_snapshot(&compacted, &mut recovered);
        assert_eq!(recovered.len(), 1);
        let (_, sections) = deepagent_core::runtime_snapshot::latest_sections(&recovered).unwrap();
        assert_eq!(sections[COLLABORATION_MODE_SECTION], EXECUTION_RULES);
        assert!(build(false, &recovered).update.is_none());
        assert!(
            build(true, &[]).update.is_some(),
            "a missing baseline is restored"
        );
    }

    #[tokio::test]
    #[cfg(feature = "web")]
    async fn all_protocols_keep_mode_updates_outside_the_stable_instructions() {
        use deepagent_models::{ModelClient, ResponseRequest, WireMode};
        use serde_json::Value;
        use std::sync::Arc;

        for mode in [
            WireMode::Responses,
            WireMode::ChatCompletions,
            WireMode::Messages,
        ] {
            let mut events = cache_http_fixture::protocol::start(mode);
            events.push(cache_http_fixture::protocol::delta(mode, "ok", 1));
            events.extend(cache_http_fixture::protocol::finish(mode, "ok", 2));
            let fixture =
                cache_http_fixture::Fixture::start(vec![cache_http_fixture::protocol::encode(
                    events,
                )])
                .await;
            let client = ModelClient::new(
                Arc::new(cache_http_fixture::Fixture::transport()),
                fixture.config(mode),
            );
            let mut history = Vec::new();
            for (planning, prompt) in [(true, "Draft the plan"), (false, "Implement it")] {
                let snapshot = SnapshotPlan::from_sections(
                    "fixed instructions".into(),
                    BTreeMap::new(),
                    &history,
                    planning,
                )
                .unwrap();
                history.push(ResponseItem::Message {
                    role: "user".into(),
                    content: prompt.into(),
                });
                history.push(snapshot.update.unwrap());
                let mut request = ResponseRequest::from_response_items(
                    "mode-fixture",
                    Some(snapshot.instructions),
                    history.clone(),
                );
                request.max_output_tokens = Some(128);
                client.stream_response(request).await.unwrap();
                if planning {
                    history.push(ResponseItem::Message {
                        role: "assistant".into(),
                        content: "A plan for review".into(),
                    });
                }
            }
            let requests = fixture.finish().await;
            assert_eq!(requests.len(), 2, "{mode:?}");
            let head = |body: &Value| match mode {
                WireMode::Responses => body["instructions"].clone(),
                WireMode::ChatCompletions => body["messages"][0].clone(),
                WireMode::Messages => body["system"].clone(),
            };
            let stable = head(&requests[0]);
            assert!(
                stable.to_string().contains("fixed instructions"),
                "{mode:?}"
            );
            assert_eq!(stable, head(&requests[1]), "{mode:?}");
            assert!(
                !stable.to_string().contains(COLLABORATION_MODE_SECTION),
                "{mode:?}"
            );
            let timeline = |body: &Value| match mode {
                WireMode::Responses => body["input"].to_string(),
                _ => body["messages"].to_string(),
            };
            let first = timeline(&requests[0]);
            let switched = timeline(&requests[1]);
            assert_eq!(
                first.matches(COLLABORATION_MODE_SECTION).count(),
                1,
                "{mode:?}"
            );
            assert_eq!(
                switched.matches(COLLABORATION_MODE_SECTION).count(),
                2,
                "{mode:?}"
            );
            assert!(
                switched.find("Plan mode is active").unwrap()
                    < switched.find("A plan for review").unwrap(),
                "{mode:?}"
            );
            assert!(
                switched.find("Implement it").unwrap()
                    < switched.find("Execution mode is active").unwrap(),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn p4_environment_changes_and_compaction_preserve_stable_prefix_on_all_protocols() {
        use deepagent_models::{
            MockTransport, ModelClient, ModelConfig, ResponseRequest, WireMode,
        };
        use std::sync::Arc;
        for mode in [
            WireMode::Responses,
            WireMode::ChatCompletions,
            WireMode::Messages,
        ] {
            let client = ModelClient::new(
                Arc::new(MockTransport::new(Vec::<String>::new())),
                ModelConfig::deepseek("canary").with_wire_mode(mode),
            );
            let mut history = Vec::new();
            let mut previous = None;
            let mut first_stable = None;
            for revision in 0..3 {
                let plan = SnapshotPlan::from_sections(
                    "fixed rules".into(),
                    BTreeMap::from([
                        (
                            "permissions".into(),
                            format!("permission revision {revision}"),
                        ),
                        (
                            "environment".into(),
                            format!("date/path/session revision {revision}"),
                        ),
                    ]),
                    &history,
                    false,
                )
                .unwrap();
                history.push(ResponseItem::Message {
                    role: "user".into(),
                    content: "same text".into(),
                });
                history.extend(plan.update);
                let request = ResponseRequest::from_response_items(
                    "synthetic",
                    Some(plan.instructions.clone()),
                    history.clone(),
                );
                let evidence = client
                    .cache_prefix_diagnostics(&request, previous.as_ref())
                    .unwrap();
                let stable =
                    first_stable.get_or_insert_with(|| evidence.stable_prefix_fingerprint.clone());
                assert_eq!(&evidence.stable_prefix_fingerprint, stable, "{mode:?}");
                if revision > 0 {
                    assert_eq!(evidence.local_change_reason, "history_appended", "{mode:?}");
                }
                previous = Some(evidence);
                assert_eq!(history.iter().filter(|item| matches!(item, ResponseItem::Message {role,content} if role == "user" && content == "same text")).count(), revision + 1);
                let mut compacted = Vec::new();
                deepagent_core::runtime_snapshot::retain_latest_snapshot(&history, &mut compacted);
                let compacted = ResponseRequest::from_response_items(
                    "synthetic",
                    Some(plan.instructions),
                    compacted,
                );
                let evidence = client
                    .cache_prefix_diagnostics(&compacted, previous.as_ref())
                    .unwrap();
                assert_eq!(&evidence.stable_prefix_fingerprint, stable, "{mode:?}");
                // A fresh process compares exactly the same content-free evidence.
                previous = Some(
                    serde_json::from_str(
                        &serde_json::to_string(previous.as_ref().unwrap()).unwrap(),
                    )
                    .unwrap(),
                );
            }
        }
    }

    #[test]
    fn h168_complete_snapshot_dedup_update_and_stable_rule_restart() {
        let first = SnapshotPlan::new(&manifest("rules", "env v1"), &[]).unwrap();
        assert_eq!(first.instructions, "rules");
        assert!(!first.restarted);
        let mut history = vec![first.update.unwrap()];
        assert!(SnapshotPlan::new(&manifest("rules", "env v1"), &history)
            .unwrap()
            .update
            .is_none());
        for dynamic in ["env v2", "", "env v1"] {
            let plan = SnapshotPlan::new(&manifest("rules", dynamic), &history).unwrap();
            assert_eq!(plan.instructions, "rules");
            let item = plan.update.unwrap();
            let s = RuntimeSnapshot::from_item(&item).unwrap();
            assert_eq!(s.series, 1);
            assert_eq!(s.revision, history.len() as u64 + 1);
            assert_eq!(s.context, dynamic);
            history.push(item);
        }
        let plan = SnapshotPlan::new(&manifest("new stable rules", "env v1"), &history).unwrap();
        assert!(plan.restarted);
        let s = RuntimeSnapshot::from_item(&plan.update.unwrap()).unwrap();
        assert_eq!((s.series, s.revision), (2, 1));
        assert_eq!(plan.instructions, "new stable rules");
    }

    #[test]
    fn h168_malformed_or_unknown_host_snapshot_fails_closed() {
        let malformed = ResponseItem::Message {
            role: "system".into(),
            content: "[DeepAgent runtime context snapshot]\n{\"version\":99}".into(),
        };
        assert!(SnapshotPlan::new(&manifest("rules", "current"), &[malformed]).is_err());
    }

    #[test]
    fn h168_bootstrap_legacy_and_rewind_use_only_visible_history() {
        let legacy = vec![ResponseItem::Message {
            role: "user".into(),
            content: "old turn".into(),
        }];
        let first = SnapshotPlan::new(&manifest("rules", "full context"), &legacy).unwrap();
        let mut history = legacy.clone();
        history.push(first.update.unwrap());
        let second = SnapshotPlan::new(&manifest("rules", "new context"), &history).unwrap();
        history.push(second.update.unwrap());
        history.pop(); // Rewind/fork retains only the chosen event prefix.
        assert!(
            SnapshotPlan::new(&manifest("rules", "full context"), &history)
                .unwrap()
                .update
                .is_none()
        );
        assert_eq!(legacy.len(), 1); // No historical event rewrite.
    }

    #[test]
    fn h168_snapshot_persistence_failure_escapes_before_adoption() {
        use deepagent_persistence::Database;
        let db = Database::open_in_memory().unwrap();
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        let plan = SnapshotPlan::new(&manifest("rules", "env"), &[]).unwrap();
        db.with_conn(|conn| {
            conn.execute(
                "DELETE FROM sessions WHERE id=?1",
                [session.id().to_string()],
            )
            .map_err(|error| CoreError::Persistence(error.to_string()))?;
            Ok(())
        })
        .unwrap();
        let result = plan.persist(&mut session);
        assert!(
            result.is_err(),
            "failed snapshot must not be adopted as committed context"
        );
    }

    #[tokio::test]
    async fn h168_production_compactor_pins_full_snapshot_for_all_native_paths() {
        use crate::context_runtime::HookedReactiveContextCompactor;
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        use deepagent_core::{clock::SystemClock, event::EventPayload, message::Message};
        use deepagent_persistence::{event_store::EventStore, Database};
        use deepagent_runtime::{CompactionTrigger, ReactiveContextCompactor};
        use deepagent_session::Session;
        use std::sync::Arc;
        for mode in 0..3 {
            let db = Arc::new(Database::open_in_memory().unwrap());
            let clock = SystemClock;
            let mut session = Session::create(&db, &clock, None).unwrap();
            let snapshot = SnapshotPlan::from_sections(
                "rules".into(),
                BTreeMap::from([("workspace".into(), "full current state".into())]),
                &[],
                true,
            )
            .unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("first"),
                })
                .unwrap();
            snapshot.persist(&mut session).unwrap();
            for n in 0..30 {
                session
                    .append_response_item(ResponseItem::Message {
                        role: if n % 2 == 0 { "user" } else { "assistant" }.into(),
                        content: format!("turn {n}: {}", "synthetic context ".repeat(80)),
                    })
                    .unwrap();
            }
            let source = crate::input_runtime::response_items_from_events(
                &EventStore::new(&db).load_session(session.id()).unwrap(),
            );
            let client = scripted_client(vec![ScriptedTransport::text(
                r#"{"goal":"synthetic summary","completed":["old work"]}"#,
            )]);
            let compactor = HookedReactiveContextCompactor::new(
                client.clone(),
                "deepseek-flash".into(),
                Arc::new(deepagent_hooks::HookRegistry::new()),
                session.id(),
                db.clone(),
            );
            let compacted = if mode == 2 {
                let note = compactor
                    .prefire_pass1_response_items(Some("rules"), &source)
                    .await
                    .unwrap()
                    .unwrap();
                compactor
                    .apply_prefire_response_items(&note, Some("rules"), &source)
                    .await
                    .unwrap()
                    .unwrap()
            } else {
                compactor
                    .compact_response_items(
                        Some("rules"),
                        &source,
                        if mode == 0 {
                            CompactionTrigger::ContextOverflow
                        } else {
                            CompactionTrigger::AutoCompactThreshold
                        },
                    )
                    .await
                    .unwrap()
                    .unwrap()
            };
            let items = compacted.response_items.unwrap();
            assert!(compacted.tokens_after < compacted.tokens_before);
            assert_eq!(
                items
                    .iter()
                    .filter(|item| RuntimeSnapshot::from_item(item).is_some())
                    .count(),
                1
            );
            let (_, sections) = deepagent_core::runtime_snapshot::latest_sections(&items).unwrap();
            assert_eq!(sections["workspace"], "full current state");
            assert_eq!(sections[COLLABORATION_MODE_SECTION], PLAN_RULES);
            let events = EventStore::new(&db).load_session(session.id()).unwrap();
            assert_eq!(
                crate::input_runtime::response_items_from_events(&events),
                items,
                "native path {mode} must replay exactly"
            );
            let count = |items: Vec<ResponseItem>| {
                client
                    .count_response_prompt(&deepagent_models::ResponseRequest::from_response_items(
                        "deepseek-flash",
                        Some("rules".into()),
                        items,
                    ))
                    .unwrap()
                    .expect("the version-matched prompt template must be used")
            };
            let expected = count(items.clone());
            assert_eq!(compacted.tokens_after as usize, expected);
            assert!(
                expected
                    > count(
                        items
                            .into_iter()
                            .filter(|item| RuntimeSnapshot::from_item(item).is_none())
                            .collect(),
                    ),
                "the pinned snapshot must contribute to the complete prompt count"
            );
        }
    }

    #[test]
    fn h168_real_session_compaction_carry_order_cold_reopen_fork_and_rewind() {
        use crate::input_runtime::{response_items_from_events, sequence_of_response_item_tail};
        use deepagent_core::{clock::SystemClock, event::EventPayload, message::Message};
        use deepagent_persistence::{event_store::EventStore, Database};
        use deepagent_session::Session;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.sqlite");
        let clock = SystemClock;
        let (id, first_sequence, expected, original) = {
            let db = Database::open(&path).unwrap();
            let mut session = Session::create(&db, &clock, None).unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("first"),
                })
                .unwrap();
            let first = SnapshotPlan::new(&manifest("rules", "env1"), &[])
                .unwrap()
                .update
                .unwrap();
            let first_sequence = session.append_response_item(first).unwrap().sequence;
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("second"),
                })
                .unwrap();
            let source = response_items_from_events(
                &EventStore::new(&db).load_session(session.id()).unwrap(),
            );
            let latest = SnapshotPlan::new(&manifest("rules", "env2"), &source)
                .unwrap()
                .update
                .unwrap();
            session.append_response_item(latest.clone()).unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("kept tail"),
                })
                .unwrap();
            let events = EventStore::new(&db).load_session(session.id()).unwrap();
            let items = response_items_from_events(&events);
            let tail = vec![items.last().unwrap().clone()];
            let cut = sequence_of_response_item_tail(&events, &tail).unwrap();
            session
                .append(EventPayload::ContextCompacted {
                    tokens_before: 100,
                    tokens_after: 20,
                    strategy: "proactive".into(),
                    summary: Some("old turns".into()),
                    first_kept_sequence: Some(cut),
                })
                .unwrap();
            let mut expected = vec![ResponseItem::Message {
                role: "user".into(),
                content: "[Earlier conversation compacted to summary]\nold turns".into(),
            }];
            expected.extend(tail);
            expected.push(latest);
            let after = ResponseItem::Message {
                role: "assistant".into(),
                content: "answer after compaction".into(),
            };
            session.append_response_item(after.clone()).unwrap();
            expected.push(after);
            let events = EventStore::new(&db).load_session(session.id()).unwrap();
            assert_eq!(response_items_from_events(&events), expected);
            assert!(
                sequence_of_response_item_tail(&events, &expected[1..]).is_some(),
                "carried snapshot does not corrupt next compaction's tail identity"
            );
            (session.id(), first_sequence, expected, events)
        };
        let db = Database::open(&path).unwrap();
        let events = EventStore::new(&db).load_session(id).unwrap();
        assert_eq!(response_items_from_events(&events), expected);
        assert_eq!(events, original, "cold replay never rewrites raw history");
        let fork = Session::fork(&db, &clock, id, first_sequence).unwrap();
        let fork_items =
            response_items_from_events(&EventStore::new(&db).load_session(fork.id()).unwrap());
        assert_eq!(latest_snapshot(&fork_items).unwrap().1.context, "env1");
        let mut session = Session::recover(&db, &clock, id).unwrap();
        session.rewind(first_sequence).unwrap();
        let rewound = response_items_from_events(&EventStore::new(&db).load_session(id).unwrap());
        assert_eq!(latest_snapshot(&rewound).unwrap().1.context, "env1");
        assert!(
            !SnapshotPlan::new(&manifest("rules", "env1"), &rewound)
                .unwrap()
                .restarted
        );
    }
}
