//! Persisted pending input, not a second run ledger. Delivery reuses normal run admission.
use super::*;
use deepagent_persistence::document_store::{DocumentBodyChange, DocumentStore};
use deepagent_persistence::run_store::RunStore;
use serde::{Deserialize, Serialize};

const COLLECTION: &str = "chat_follow_ups";
const MAX_PENDING: usize = 32;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FollowUpRequest {
    pub id: String,
    pub prompt: String,
    pub behavior: crate::settings::FollowUpBehavior,
    pub target_run_id: Option<String>,
    pub env_mode: Option<String>,
    pub connection_id: Option<String>,
    pub attachments: Vec<deepagent_runtime::InputAttachment>,
    pub initial_plan_mode: bool,
    pub goal_input: Option<crate::goal_mode::GoalRunInput>,
    pub overrides: HarnessRunOverrides,
    /// Exact editable text and its execution context, kept separate from UI metadata.
    pub editor: Option<FollowUpEditor>,
    /// The UI's original text and attachment references, never execution authority.
    pub display: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowUpEditor {
    pub prefix: String,
    pub text: String,
    pub suffix: String,
}

impl FollowUpEditor {
    fn prompt(&self) -> String {
        format!("{}{}{}", self.prefix, self.text, self.suffix)
    }
}

impl FollowUpRequest {
    pub fn run_id(&self) -> String {
        format!("followup-{}", self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FollowUpEntry {
    pub request: FollowUpRequest,
    pub state: FollowUpState,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUpState {
    Queued,
    Editing,
    Dispatching,
    Running,
    Failed,
    Uncertain,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowUpQueue {
    pub revision: u64,
    pub paused: bool,
    pub items: Vec<FollowUpEntry>,
}

pub struct FollowUpAdmission {
    prepared: Option<crate::run_assembler::PreparedChatRun>,
}

impl ChatService {
    pub fn follow_up_queue(&self, session: &str) -> Result<FollowUpQueue> {
        session.parse::<deepagent_core::id::SessionId>()?;
        DocumentStore::new(&self.db)
            .get_body_bounded(COLLECTION, session, 1024 * 1024)?
            .map(|body| decode(&body))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    fn edit_follow_ups<T>(
        &self,
        session: &str,
        edit: impl Fn(&mut FollowUpQueue) -> Result<T>,
    ) -> Result<T> {
        session.parse::<deepagent_core::id::SessionId>()?;
        let store = DocumentStore::new(&self.db);
        for _ in 0..8 {
            let prior = store.get_body_bounded(COLLECTION, session, 1024 * 1024)?;
            let mut queue = prior
                .as_deref()
                .map(decode)
                .transpose()?
                .unwrap_or_default();
            let before = serde_json::to_string(&queue)?;
            let result = edit(&mut queue)?;
            // Passive observations and refused claims never create or rewrite documents.
            if before == serde_json::to_string(&queue)? {
                return Ok(result);
            }
            queue.revision = queue
                .revision
                .checked_add(1)
                .ok_or_else(|| CoreError::invalid("input queue revision exhausted"))?;
            let body = serde_json::to_string(&queue)?;
            if body.len() > 1024 * 1024 {
                return Err(CoreError::invalid("pending input storage limit reached"));
            }
            if store.compare_exchange_bodies(
                &[DocumentBodyChange {
                    collection: COLLECTION,
                    id: session,
                    expected: prior.as_deref(),
                    body: &body,
                }],
                deepagent_core::clock::Timestamp::from_millis(now()),
            )? {
                return Ok(result);
            }
        }
        Err(CoreError::other(
            "pending inputs changed concurrently; retry",
        ))
    }

    pub fn enqueue_follow_up(
        &self,
        session: &str,
        mut request: FollowUpRequest,
    ) -> Result<FollowUpQueue> {
        crate::ArchiveService::new(self.db.clone()).require_active(session)?;
        RunStore::new(&self.db).require_session_open(session)?;
        if request.id.is_empty()
            || request.id.len() > 128
            || !request
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(CoreError::invalid("invalid pending input id"));
        }
        if request.prompt.trim().is_empty() && request.attachments.is_empty() {
            return Err(CoreError::invalid("pending input is empty"));
        }
        if serde_json::to_vec(&request)?.len() > 1024 * 1024 {
            return Err(CoreError::invalid("pending input exceeds 1 MiB"));
        }
        if request
            .editor
            .as_ref()
            .is_some_and(|editor| editor.prompt() != request.prompt)
        {
            return Err(CoreError::invalid(
                "pending input text does not match its context",
            ));
        }
        if !matches!(
            request.env_mode.as_deref(),
            None | Some("local") | Some("remote")
        ) || (request.env_mode.as_deref() == Some("remote") && request.connection_id.is_none())
        {
            return Err(CoreError::invalid(
                "invalid pending input execution environment",
            ));
        }
        // Freeze model identity, never the old permission grant. Execution rechecks permissions.
        if request.overrides.provider.is_none() && request.overrides.model.is_none() {
            if let Some(selection) = self.db.harness_chat_model_selection()? {
                request.overrides.provider = Some(selection.provider_id);
                request.overrides.model = Some(selection.model_name);
            }
        }
        request.overrides.permission_profile = None;
        request.overrides.sandbox_backend = None;
        self.edit_follow_ups(session, |queue| {
            if let Some(existing) = queue
                .items
                .iter()
                .find(|item| item.request.id == request.id)
            {
                if serde_json::to_value(&existing.request)? != serde_json::to_value(&request)? {
                    return Err(CoreError::invalid(
                        "pending input id already used for different content",
                    ));
                }
                return Ok(());
            }
            if let Some(run) = RunStore::new(&self.db).get(&request.run_id())? {
                if run.session_id != session {
                    return Err(CoreError::invalid(
                        "pending input id belongs to another session",
                    ));
                }
                return Ok(());
            }
            if queue.items.len() >= MAX_PENDING {
                return Err(CoreError::invalid("pending input queue is full (32)"));
            }
            let item = FollowUpEntry {
                request: request.clone(),
                state: FollowUpState::Queued,
                error: None,
            };
            if request.behavior == crate::settings::FollowUpBehavior::Guide {
                queue.items.insert(0, item);
            } else {
                queue.items.push(item);
            }
            Ok(())
        })?;
        self.follow_up_queue(session)
    }

    pub fn pause_follow_ups(&self, session: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            queue.paused = true;
            Ok(())
        })
    }
    pub fn resume_follow_ups(&self, session: &str) -> Result<()> {
        crate::ArchiveService::new(self.db.clone()).require_active(session)?;
        self.edit_follow_ups(session, |queue| {
            queue.paused = false;
            Ok(())
        })
    }
    pub fn begin_follow_up_edit(&self, session: &str, id: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            if queue
                .items
                .iter()
                .any(|item| item.state == FollowUpState::Editing && item.request.id != id)
            {
                return Err(CoreError::invalid("请先完成当前消息的编辑"));
            }
            let item = queue
                .items
                .iter_mut()
                .find(|item| item.request.id == id)
                .ok_or_else(|| CoreError::not_found("queued input"))?;
            if !matches!(item.state, FollowUpState::Queued | FollowUpState::Editing) {
                return Err(CoreError::invalid("消息已派发，无法撤回编辑"));
            }
            if item.request.editor.is_none() {
                let text = item.request.display["text"]
                    .as_str()
                    .unwrap_or(&item.request.prompt);
                let text = text.trim();
                // Old queues have no template. Only recover an unambiguous exact text span.
                let matches: Vec<_> = item.request.prompt.match_indices(text).collect();
                if text.is_empty() || matches.len() != 1 {
                    return Err(CoreError::invalid(
                        "旧消息的输入内容无法还原，请移除后重新发送",
                    ));
                }
                let start = matches[0].0;
                item.request.editor = Some(FollowUpEditor {
                    prefix: item.request.prompt[..start].into(),
                    text: text.into(),
                    suffix: item.request.prompt[start + text.len()..].into(),
                });
            }
            item.state = FollowUpState::Editing;
            Ok(())
        })
    }

    pub fn cancel_follow_up_edit(&self, session: &str, id: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            let item = queue
                .items
                .iter_mut()
                .find(|item| item.request.id == id)
                .ok_or_else(|| CoreError::not_found("editing input"))?;
            if item.state != FollowUpState::Editing {
                return Err(CoreError::invalid("消息已不在编辑状态"));
            }
            item.state = FollowUpState::Queued;
            Ok(())
        })
    }

    pub fn edit_follow_up(&self, session: &str, id: &str, prompt: &str) -> Result<()> {
        if prompt.trim().is_empty() || prompt.len() > 1024 * 1024 {
            return Err(CoreError::invalid("invalid pending input text"));
        }
        self.edit_follow_ups(session, |queue| {
            let item = queue
                .items
                .iter_mut()
                .find(|item| item.request.id == id)
                .ok_or_else(|| CoreError::not_found("pending input"))?;
            if item.state != FollowUpState::Editing {
                return Err(CoreError::invalid("消息已不在编辑状态，请刷新队列"));
            }
            let editor = item
                .request
                .editor
                .as_mut()
                .ok_or_else(|| CoreError::invalid("missing input text context"))?;
            editor.text = prompt.trim().to_string();
            item.request.prompt = editor.prompt();
            item.request.display["text"] = serde_json::Value::String(editor.text.clone());
            if let Some(crate::goal_mode::GoalRunInput::Start { objective }) =
                &mut item.request.goal_input
            {
                *objective = editor.text.clone();
            }
            item.state = FollowUpState::Queued;
            Ok(())
        })
    }
    pub fn guide_follow_up(&self, session: &str, id: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            if queue
                .items
                .iter()
                .any(|item| item.state == FollowUpState::Editing)
            {
                return Err(CoreError::invalid("请先完成当前消息的编辑"));
            }
            let index = queue
                .items
                .iter()
                .position(|item| item.request.id == id && item.state == FollowUpState::Queued)
                .ok_or_else(|| CoreError::not_found("queued input"))?;
            let mut item = queue.items.remove(index);
            item.request.behavior = crate::settings::FollowUpBehavior::Guide;
            item.request.target_run_id = None;
            queue.items.insert(0, item);
            queue.paused = false;
            Ok(())
        })
    }
    pub fn remove_follow_up(&self, session: &str, id: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            if queue.items.iter().any(|item| {
                item.request.id == id
                    && matches!(
                        item.state,
                        FollowUpState::Dispatching | FollowUpState::Running
                    )
            }) {
                return Err(CoreError::invalid("input is being dispatched"));
            }
            queue.items.retain(|item| item.request.id != id);
            Ok(())
        })
    }

    /// Explicit user retry gets a new identity; uncertain work is never auto-replayed.
    pub fn retry_follow_up(&self, session: &str, id: &str) -> Result<()> {
        crate::ArchiveService::new(self.db.clone()).require_active(session)?;
        let new_id = deepagent_core::id::EventId::new().to_string();
        self.edit_follow_ups(session, |queue| {
            let item = queue
                .items
                .iter_mut()
                .find(|item| item.request.id == id)
                .ok_or_else(|| CoreError::not_found("pending input"))?;
            if !matches!(item.state, FollowUpState::Failed | FollowUpState::Uncertain) {
                return Err(CoreError::invalid("input is not awaiting recovery"));
            }
            item.request.id = new_id.clone();
            item.request.target_run_id = None;
            item.request.behavior = crate::settings::FollowUpBehavior::Queue;
            item.state = FollowUpState::Queued;
            item.error = None;
            queue.paused = false;
            Ok(())
        })
    }

    /// A committed claim precedes normal admission. A crash in that gap is uncertain,
    /// never an excuse to run side effects for a second time.
    pub fn claim_follow_up(&self, session: &str) -> Result<Option<FollowUpRequest>> {
        self.edit_follow_ups(session, |queue| {
            if queue.paused
                || queue.items.iter().any(|item| {
                    matches!(
                        item.state,
                        FollowUpState::Failed | FollowUpState::Uncertain | FollowUpState::Editing
                    )
                })
            {
                return Ok(None);
            }
            let index = queue
                .items
                .iter()
                .position(|item| {
                    item.state == FollowUpState::Queued
                        && item.request.behavior == crate::settings::FollowUpBehavior::Guide
                })
                .or_else(|| {
                    queue
                        .items
                        .iter()
                        .position(|item| item.state == FollowUpState::Queued)
                });
            let Some(index) = index else {
                return Ok(None);
            };
            let in_dispatch = queue.items.iter().any(|item| {
                matches!(
                    item.state,
                    FollowUpState::Dispatching | FollowUpState::Running
                )
            });
            let item = &mut queue.items[index];
            let active = RunStore::new(&self.db)
                .list_unfinished()?
                .into_iter()
                .filter(|run| run.session_id == session)
                .max_by_key(|run| run.created_at);
            if in_dispatch && item.request.behavior != crate::settings::FollowUpBehavior::Guide {
                return Ok(None);
            }
            if active.is_some() && item.request.behavior != crate::settings::FollowUpBehavior::Guide
            {
                return Ok(None);
            }
            if let Some(run) = active {
                // Bind steering to the exact current run, not a later unrelated turn.
                if item.request.target_run_id.is_none() {
                    item.request.target_run_id = Some(run.id);
                }
            } else {
                item.request.target_run_id = None;
            }
            item.state = FollowUpState::Dispatching;
            Ok(Some(item.request.clone()))
        })
    }

    pub fn finish_follow_up(
        &self,
        session: &str,
        id: &str,
        succeeded: bool,
        error: Option<String>,
    ) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            if succeeded {
                queue.items.retain(|item| item.request.id != id);
            } else {
                queue.paused = true;
                if let Some(item) = queue.items.iter_mut().find(|item| item.request.id == id) {
                    item.state = FollowUpState::Failed;
                    item.error = error.clone();
                }
            }
            Ok(())
        })
    }

    /// An input claim is not a run. Publish Running only after the coordinator's durable receipt.
    pub fn acknowledge_follow_up_admission(&self, session: &str, id: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            let item = queue
                .items
                .iter_mut()
                .find(|item| item.request.id == id)
                .ok_or_else(|| CoreError::not_found("claimed input"))?;
            if item.state != FollowUpState::Dispatching {
                return Err(CoreError::invalid("input is not awaiting admission"));
            }
            let run = RunStore::new(&self.db)
                .get(&item.request.run_id())?
                .filter(|run| run.session_id == session && run.finished_at.is_none())
                .ok_or_else(|| CoreError::invalid("input has no active run admission"))?;
            let _ = run;
            item.state = FollowUpState::Running;
            Ok(())
        })
    }

    pub fn follow_up_run_finished(
        &self,
        session: &str,
        run_id: &str,
        succeeded: bool,
    ) -> Result<()> {
        if DocumentStore::new(&self.db)
            .get(COLLECTION, session)?
            .is_none()
        {
            return Ok(());
        }
        self.edit_follow_ups(session, |queue| {
            let superseded = queue.items.iter().any(|item| {
                item.request.target_run_id.as_deref() == Some(run_id)
                    && matches!(
                        item.state,
                        FollowUpState::Dispatching | FollowUpState::Running
                    )
            });
            if succeeded || superseded {
                queue.items.retain(|item| item.request.run_id() != run_id);
            } else {
                queue.paused = true;
                for item in &mut queue.items {
                    if item.request.run_id() == run_id {
                        item.state = FollowUpState::Failed;
                        item.error = Some("任务停止或失败，请检查会话；队列已暂停".into());
                    }
                }
            }
            Ok(())
        })
    }

    /// The primary host calls this once after its existing unfinished-run recovery.
    pub fn recover_follow_ups(&self) -> Result<()> {
        for session in DocumentStore::new(&self.db).ids(COLLECTION)? {
            self.recover_follow_up_session(&session)?;
        }
        Ok(())
    }

    /// Recovery is session scoped so corrupt or future-version records cannot disable all inboxes.
    pub fn recover_follow_up_session(&self, session: &str) -> Result<()> {
        self.edit_follow_ups(session, |queue| {
            if !queue.items.is_empty() {
                queue.paused = true;
            }
            let mut completed = Vec::new();
            for item in &queue.items {
                if matches!(
                    item.state,
                    FollowUpState::Dispatching | FollowUpState::Running
                ) && RunStore::new(&self.db)
                    .get(&item.request.run_id())?
                    .is_some_and(|run| {
                        run.terminal_kind.as_deref()
                            == Some(deepagent_runtime::TerminalKind::Succeeded.label())
                    })
                {
                    completed.push(item.request.id.clone());
                }
            }
            queue
                .items
                .retain(|item| !completed.contains(&item.request.id));
            for item in &mut queue.items {
                if matches!(
                    item.state,
                    FollowUpState::Dispatching | FollowUpState::Running
                ) {
                    item.state = FollowUpState::Uncertain;
                    item.error =
                        Some("软件重启前的派发结果待确认，请检查会话后移除或重新提交".into());
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Same preparation and replacement transaction as Harness turn/steer, with
    /// the desktop's attachment and remote context supplied before tool assembly.
    pub fn admit_follow_up_run(
        &self,
        session: &str,
        request: &FollowUpRequest,
    ) -> Result<FollowUpAdmission> {
        if request.target_run_id.is_none() {
            return self
                .admit_run_input(&request.run_id(), session, &request.prompt)
                .map(|prepared| FollowUpAdmission { prepared });
        }
        if request.initial_plan_mode || request.goal_input.is_some() {
            return Err(CoreError::invalid(
                "引导不能同时开启新目标或计划模式，请使用排队发送",
            ));
        }
        if crate::slash_runtime::parse_builtin_slash_command(&request.prompt, Some(session))?
            .is_some()
        {
            return Err(CoreError::invalid(
                "控制命令不能引导运行中的任务，请先排队或停止任务",
            ));
        }
        let prepare = || {
            let prepared = self
                .run_assembler()
                .with_attachments(request.attachments.clone())
                .prepare_chat_input(
                    &request.run_id(),
                    session,
                    Some(&request.prompt),
                    request.overrides.clone(),
                    request.env_mode.as_deref(),
                    request.connection_id.as_deref(),
                )?;
            prepared.require_model_ready()?;
            let snapshot = prepared.capability_snapshot().clone();
            Ok((prepared, Some(snapshot)))
        };
        self.coordinator
            .admit_prepared(
                &request.run_id(),
                session,
                request.target_run_id.as_deref(),
                None,
                prepare,
            )?
            .map(|prepared| FollowUpAdmission {
                prepared: Some(prepared),
            })
            .ok_or_else(|| CoreError::invalid("当前运行已变化，原任务未被修改，请重新提交"))
    }

    pub async fn run_prepared_follow_up<F, A>(
        &self,
        admission: FollowUpAdmission,
        session: &str,
        request: FollowUpRequest,
        event: F,
        approval: A,
    ) -> Result<String>
    where
        F: Fn(RuntimeEvent) + Send + 'static,
        A: Fn(ApprovalRequestDto) + Send + Sync + 'static,
    {
        let run_id = request.run_id();
        let mut assembler = self
            .run_assembler()
            .with_attachments(request.attachments.clone());
        assembler.goal_input = request.goal_input;
        assembler.prepared_run = admission.prepared;
        assembler
            .run(
                &request.prompt,
                Some(session),
                request.env_mode.as_deref(),
                request.connection_id.as_deref(),
                Vec::new(),
                None,
                request.initial_plan_mode,
                Some(&run_id),
                request.overrides,
                event,
                approval,
            )
            .await
    }
}

fn decode(body: &str) -> Result<FollowUpQueue> {
    serde_json::from_str(body)
        .map_err(|_| CoreError::Persistence("invalid persisted pending inputs".into()))
}
fn now() -> i64 {
    use deepagent_core::clock::{Clock, SystemClock};
    SystemClock.now().as_millis()
}

#[cfg(test)]
#[path = "follow_up_tests.rs"]
mod tests;
