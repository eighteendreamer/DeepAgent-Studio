//! Conversation binding journal in the existing document store. It is not a
//! run store: execution/approvals/cancellation remain owned by AgentKernel.
use super::*;
use deepagent_core::{
    clock::{Clock, SystemClock},
    error::CoreError,
    id::{EventId, SessionId},
};
use deepagent_persistence::{
    document_store::{DocumentBodyChange, DocumentBodyDelete, DocumentStore},
    event_store::EventStore,
    Database,
};
use serde::{Deserialize, Serialize};

const COLLECTION: &str = "session_worktree_bindings";
const MAX_BODY: usize = 16 * 1024;

#[derive(Clone)]
/// Existing document-store journal for one conversation's host worktree binding.
pub struct WorktreeSessionPersistence {
    db: Arc<Database>,
    session_id: SessionId,
    root: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    version: u8,
    root: String,
    state: Binding,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
enum Binding {
    Creating {
        name: String,
        owner: String,
    },
    Active {
        active: ActiveWorktree,
    },
    Removing {
        active: ActiveWorktree,
        discard: bool,
    },
}

impl WorktreeSessionPersistence {
    /// Bind to an exact workspace; storage is read lazily only on tool invocation.
    pub fn new(db: Arc<Database>, session_id: SessionId, root: String) -> Self {
        Self {
            db,
            session_id,
            root,
        }
    }

    async fn database<T, F>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Self) -> Result<T> + Send + 'static,
    {
        static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let permit = READERS
            .acquire()
            .await
            .map_err(|e| CoreError::other(e.to_string()))?;
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            operation(&this)
        })
        .await
        .map_err(|e| CoreError::other(format!("worktree binding worker: {e}")))?
    }

    async fn load(&self) -> Result<Option<(Record, String)>> {
        self.database(|this| {
            let store = DocumentStore::new(&this.db);
            let Some(body) = store.get_body_bounded(COLLECTION,&this.session_id.to_string(),MAX_BODY)? else { return Ok(None); };
            let record: Record = serde_json::from_str(&body).map_err(|e|CoreError::invalid(format!("invalid worktree binding: {e}")))?;
            if record.version!=1 || record.root!=this.root {
                return Err(CoreError::invalid("worktree binding belongs to another workspace or unsupported version; retained"));
            }
            if matches!(&record.state,Binding::Active {active}|Binding::Removing {active,..} if active.owner.is_none()) {
                return Err(CoreError::invalid("persisted worktree binding has no operation owner; retained"));
            }
            Ok(Some((record,body)))
        }).await
    }

    async fn exchange(
        &self,
        expected: Option<String>,
        next: Option<Record>,
    ) -> Result<Option<String>> {
        self.database(move |this| {
            if EventStore::new(&this.db)
                .get_session(this.session_id)?
                .is_none()
            {
                return Err(CoreError::invalid(
                    "worktree binding requires an existing conversation",
                ));
            }
            let body = next
                .map(|record| serde_json::to_string(&record))
                .transpose()
                .map_err(|e| CoreError::invalid(e.to_string()))?;
            if body.as_ref().is_some_and(|body| body.len() > MAX_BODY) {
                return Err(CoreError::invalid("worktree binding exceeds size budget"));
            }
            let store = DocumentStore::new(&this.db);
            let id = this.session_id.to_string();
            let changed = match body.as_deref() {
                Some(body) => store.compare_exchange_bodies(
                    &[DocumentBodyChange {
                        collection: COLLECTION,
                        id: &id,
                        expected: expected.as_deref(),
                        body,
                    }],
                    SystemClock.now(),
                )?,
                None => store.compare_exchange_bodies_and_delete(
                    &[],
                    &[DocumentBodyDelete {
                        collection: COLLECTION,
                        id: &id,
                        expected: expected
                            .as_deref()
                            .ok_or_else(|| CoreError::invalid("missing binding revision"))?,
                    }],
                    SystemClock.now(),
                )?,
            };
            if !changed {
                return Err(CoreError::invalid(
                    "worktree binding changed concurrently; reload before retrying",
                ));
            }
            Ok(body)
        })
        .await
    }

    fn record(&self, state: Binding) -> Record {
        Record {
            version: 1,
            root: self.root.clone(),
            state,
        }
    }

    pub(super) async fn enter<E: CommandExecutor>(
        &self,
        executor: &E,
        name: Option<&str>,
    ) -> std::result::Result<ActiveWorktree, String> {
        let (record, body) = match self.load().await.map_err(|e| e.to_string())? {
            Some((record, body)) => (record, body),
            None => {
                let record = self.record(Binding::Creating {
                    name: name.map(str::to_owned).unwrap_or_else(generated_name),
                    owner: EventId::new().to_string(),
                });
                let body = self
                    .exchange(None, Some(record.clone()))
                    .await
                    .map_err(|e| e.to_string())?
                    .unwrap();
                (record, body)
            }
        };
        let (planned, owner) = match record.state {
            Binding::Creating { name, owner } => (name, owner),
            Binding::Active { active } => {
                return Err(format!(
                    "already in a worktree session at {}; call exit_worktree first",
                    active.path
                ))
            }
            Binding::Removing { .. } => {
                return Err(
                    "worktree removal is pending; retry exit_worktree before entering".into(),
                )
            }
        };
        if name.is_some_and(|name| planned != name) {
            return Err(format!(
                "worktree creation for {planned} is pending; retry that name"
            ));
        }
        let active: ActiveWorktree = native_result(
            executor
                .write_git(
                    WriteRequest::EnterWorktree {
                        name: planned,
                        owner: Some(owner),
                    },
                    &self.root,
                )
                .await,
        )?;
        self.exchange(
            Some(body),
            Some(self.record(Binding::Active {
                active: active.clone(),
            })),
        )
        .await
        .map_err(|e| {
            format!("worktree exists; binding finalization failed, retry enter_worktree: {e}")
        })?;
        Ok(active)
    }

    pub(super) async fn exit<E: CommandExecutor>(
        &self,
        executor: &E,
        args: &serde_json::Value,
    ) -> Result<ToolOutput> {
        let Some((record, body)) = self.load().await? else {
            return Ok(ToolOutput::failure(
                "no active worktree binding for this conversation",
            ));
        };
        let (active, previous_discard) = match record.state {
            Binding::Active { active } => (active, None),
            Binding::Removing { active, discard } => (active, Some(discard)),
            Binding::Creating { name, .. } => {
                if args.get("action").and_then(|v| v.as_str()) == Some("keep") {
                    self.exchange(Some(body), None).await?;
                    return Ok(ToolOutput::success(
                        serde_json::json!({"action":"keep","message":format!("Cleared pending creation for {name}; any existing workspace and branch remain on disk.")}),
                    ));
                }
                return Ok(ToolOutput::failure(format!("worktree creation for {name} is pending; retry enter_worktree before removing it")));
            }
        };
        match args.get("action").and_then(|v| v.as_str()).unwrap_or("") {
            "keep" => {
                if previous_discard.is_some() {
                    return Ok(ToolOutput::failure("removal is pending; keep cannot supersede a possibly running removal. Retain the binding or retry remove with the original discard_changes choice"));
                }
                let inspected: std::result::Result<ActiveWorktree, _> = native_result(
                    executor
                        .write_git(
                            WriteRequest::InspectWorktree {
                                active: active.clone(),
                            },
                            &self.root,
                        )
                        .await,
                );
                if let Err(error) = inspected {
                    return Ok(ToolOutput::failure(format!(
                        "cannot validate retained worktree; binding kept: {error}"
                    )));
                }
                self.exchange(Some(body), None).await?;
                Ok(ToolOutput::success(
                    serde_json::json!({"action":"keep","worktree_path":active.path,"branch":active.branch,"message":"Left the worktree session; files and branch remain on disk."}),
                ))
            }
            "remove" => {
                let requested = args
                    .get("discard_changes")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if previous_discard.is_some_and(|discard| discard != requested) {
                    return Ok(ToolOutput::failure("pending removal must be retried with its original discard_changes choice; use keep to retain an existing workspace"));
                }
                let pending = self.record(Binding::Removing {
                    active: active.clone(),
                    discard: requested,
                });
                let body = self.exchange(Some(body), Some(pending)).await?.unwrap();
                let outcome: SessionRemoval = match native_result(
                    executor
                        .write_git(
                            WriteRequest::RemoveWorktree {
                                active: active.clone(),
                                discard: requested,
                            },
                            &self.root,
                        )
                        .await,
                ) {
                    Ok(outcome) => outcome,
                    Err(error) => {
                        return Ok(ToolOutput::failure(format!(
                            "worktree binding retained for removal recovery: {error}"
                        )))
                    }
                };
                if outcome.removed {
                    self.exchange(Some(body), None).await?;
                    Ok(removed_output(&active, outcome))
                } else {
                    self.exchange(Some(body), Some(self.record(Binding::Active { active })))
                        .await?;
                    Ok(refused_removal(outcome))
                }
            }
            _ => Ok(ToolOutput::failure(
                "invalid action: expected keep or remove",
            )),
        }
    }
}
