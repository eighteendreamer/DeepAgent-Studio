//! A goal is a projection of the existing session stream. Goal mutation and
//! Plan mode selection both validate under the same session file lock.
use super::*;
use deepagent_core::event::{GoalStatus, SessionGoal};

const VERSION: u32 = 1;
const MAX_OBJECTIVE_CHARS: usize = 4_000;

pub enum GoalChange {
    Start {
        objective: String,
        run_id: String,
    },
    Edit(EventId, String),
    Resume {
        revision: EventId,
        run_id: String,
    },
    Pause(EventId),
    Clear(EventId),
    /// A run may only settle the revision it actually worked on.
    Settle(EventId, GoalStatus, String),
}

pub(super) fn project(loaded: &session_files::LoadedSessionFile) -> Result<Option<SessionGoal>> {
    Ok(project_history(loaded.header.id, &loaded.events)?.0)
}

/// Read the exact revision owned by the run from its already-loaded history.
pub fn active_goal_for_run(
    id: SessionId,
    run_id: &str,
    events: &[Event],
) -> Result<Option<SessionGoal>> {
    let (goal, owner) = project_history(id, events)?;
    Ok(goal.filter(|goal| owner == Some(run_id) && goal.status == GoalStatus::Active))
}

fn project_history(id: SessionId, events: &[Event]) -> Result<(Option<SessionGoal>, Option<&str>)> {
    let mut result = None;
    let mut active_run = None;
    let mut pending = None;
    for event in events {
        match &event.payload {
            EventPayload::GoalChanged {
                version,
                owner,
                run_id,
                goal,
            } if *owner == id => {
                if *version != VERSION {
                    return Err(CoreError::invalid("unsupported persisted goal version"));
                }
                result = goal.clone();
                active_run = run_id.as_deref();
                pending = None;
            }
            EventPayload::GoalSettlementProposed {
                version,
                owner,
                revision,
                status,
                detail,
            } if *owner == id
                && result
                    .as_ref()
                    .is_some_and(|goal| goal.revision == *revision) =>
            {
                if *version != VERSION
                    || !matches!(status, GoalStatus::Blocked | GoalStatus::Complete)
                {
                    return Err(CoreError::invalid("invalid persisted goal settlement"));
                }
                pending = Some((*status, detail.as_str()));
            }
            EventPayload::RunTerminal {
                run_id: Some(run_id),
                kind,
                ..
            } if active_run == Some(run_id.as_str()) => {
                if let Some(goal) = result
                    .as_mut()
                    .filter(|goal| goal.status == GoalStatus::Active)
                {
                    let (status, detail) = match kind.as_str() {
                        "cancelled" => (GoalStatus::Paused, "The run was stopped."),
                        "succeeded" => pending.take().unwrap_or((
                            GoalStatus::Blocked,
                            "The run ended without settling the goal.",
                        )),
                        _ => (
                            GoalStatus::Blocked,
                            "The run failed. See the run error before resuming.",
                        ),
                    };
                    transition(goal, status, event.timestamp, Some(detail.into()));
                    goal.revision = event.id;
                }
                active_run = None;
                pending = None;
            }
            EventPayload::SessionEnded { .. } => {
                result = None;
                active_run = None;
                pending = None;
            }
            _ => {}
        }
    }
    Ok((result, active_run))
}

fn objective(text: String) -> Result<String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_OBJECTIVE_CHARS {
        return Err(CoreError::invalid("Goal must contain 1–4000 characters"));
    }
    Ok(text.to_owned())
}

fn transition(goal: &mut SessionGoal, status: GoalStatus, now: Timestamp, detail: Option<String>) {
    if let Some(resumed_at) = goal.resumed_at {
        goal.elapsed_ms = goal.elapsed_ms.saturating_add(
            now.as_millis()
                .saturating_sub(resumed_at.as_millis())
                .max(0),
        );
    }
    goal.status = status;
    goal.resumed_at = (status == GoalStatus::Active).then_some(now);
    goal.detail = detail;
}

impl EventStore<'_> {
    pub fn session_goal(&self, id: SessionId) -> Result<Option<SessionGoal>> {
        let loaded = self
            .load_session_file(id)?
            .ok_or_else(|| CoreError::not_found(format!("session {id}")))?;
        project(&loaded)
    }

    /// Read the run that owns this revision; stale controls still go through
    /// the compare-and-set check before the caller cancels this captured run.
    pub fn goal_run_id(&self, id: SessionId) -> Result<Option<String>> {
        let loaded = self
            .load_session_file(id)?
            .ok_or_else(|| CoreError::not_found(format!("session {id}")))?;
        Ok(project_history(id, &loaded.events)?.1.map(str::to_owned))
    }

    pub fn change_session_goal(
        &self,
        id: SessionId,
        change: GoalChange,
        now: Timestamp,
    ) -> Result<Option<SessionGoal>> {
        let _activity = self.acquire_activity(id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), id)?;
        let loaded = session_files::load(&self.db.session_files_root(), id)?
            .ok_or_else(|| CoreError::not_found(format!("session {id}")))?;
        verify_contiguous(&loaded.events, id, 0)?;
        let mut current = project(&loaded)?;
        let run_id = match &change {
            GoalChange::Start { run_id, .. } | GoalChange::Resume { run_id, .. } => {
                Some(run_id.clone())
            }
            _ => None,
        };
        if run_id.is_some() {
            if loaded
                .events
                .iter()
                .rev()
                .find_map(|event| event.payload.session_lifecycle_ended())
                .unwrap_or(false)
            {
                return Err(CoreError::invalid(
                    "Cannot start a goal in a closed session",
                ));
            }
            match super::plan_mode::project(&loaded)? {
                Some(mode) if !mode.active => {}
                _ => {
                    return Err(CoreError::invalid(
                        "Select execution mode before starting a goal",
                    ))
                }
            }
        }
        let next = match change {
            GoalChange::Start {
                objective: text, ..
            } => {
                if current.is_some_and(|goal| goal.status != GoalStatus::Complete) {
                    return Err(CoreError::invalid("This session already has a goal"));
                }
                Some(SessionGoal {
                    revision: EventId::nil(),
                    objective: objective(text)?,
                    status: GoalStatus::Active,
                    elapsed_ms: 0,
                    resumed_at: Some(now),
                    detail: None,
                })
            }
            GoalChange::Settle(revision, status, detail) => {
                if current.as_ref().is_some_and(|goal| {
                    goal.revision == revision && goal.status == GoalStatus::Active
                }) {
                    if !matches!(status, GoalStatus::Blocked | GoalStatus::Complete) {
                        return Err(CoreError::invalid("Invalid goal settlement status"));
                    }
                    self.append_locked(
                        id,
                        EventPayload::GoalSettlementProposed {
                            version: VERSION,
                            owner: id,
                            revision,
                            status,
                            detail,
                        },
                        now,
                    )?;
                }
                return Ok(current);
            }
            change => {
                let revision = match &change {
                    GoalChange::Edit(revision, _)
                    | GoalChange::Resume { revision, .. }
                    | GoalChange::Pause(revision)
                    | GoalChange::Clear(revision) => *revision,
                    _ => unreachable!(),
                };
                let goal = current
                    .as_mut()
                    .filter(|goal| goal.revision == revision)
                    .ok_or_else(|| {
                        CoreError::invalid("The goal changed; reload it and try again")
                    })?;
                match change {
                    GoalChange::Clear(_) => None,
                    GoalChange::Edit(_, text) if goal.status != GoalStatus::Complete => {
                        goal.objective = objective(text)?;
                        transition(goal, GoalStatus::Paused, now, None);
                        current
                    }
                    GoalChange::Resume { .. } if goal.status != GoalStatus::Complete => {
                        transition(goal, GoalStatus::Active, now, None);
                        current
                    }
                    GoalChange::Pause(_) if goal.status == GoalStatus::Active => {
                        transition(goal, GoalStatus::Paused, now, None);
                        current
                    }
                    _ => return Err(CoreError::invalid("Invalid goal status transition")),
                }
            }
        }
        .map(|mut goal| {
            goal.revision = EventId::new();
            goal
        });
        self.append_locked(
            id,
            EventPayload::GoalChanged {
                version: VERSION,
                owner: id,
                run_id,
                goal: next.clone(),
            },
            now,
        )?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_terminal_owns_settlement_even_after_interruption_or_fork() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let session = SessionId::new();
        let now = Timestamp::from_millis;
        store.create_session(session, None, now(1)).unwrap();
        let mut goal = store
            .change_session_goal(
                session,
                GoalChange::Start {
                    objective: "inspect isolated fixture".into(),
                    run_id: "first".into(),
                },
                now(2),
            )
            .unwrap()
            .unwrap();
        store
            .change_session_goal(
                session,
                GoalChange::Settle(goal.revision, GoalStatus::Complete, "verified".into()),
                now(3),
            )
            .unwrap();
        assert_eq!(store.session_goal(session).unwrap(), Some(goal.clone()));
        let terminal = |run: &str, kind: &str| EventPayload::RunTerminal {
            run_id: Some(run.into()),
            task_id: None,
            kind: kind.into(),
            reason: None,
        };
        store
            .append(session, terminal("unrelated", "succeeded"), now(4))
            .unwrap();
        assert_eq!(store.session_goal(session).unwrap(), Some(goal));
        store
            .append(session, terminal("first", "cancelled"), now(5))
            .unwrap();
        goal = store.session_goal(session).unwrap().unwrap();
        assert_eq!(goal.status, GoalStatus::Paused);
        let resumed = store
            .change_session_goal(
                session,
                GoalChange::Resume {
                    revision: goal.revision,
                    run_id: "second".into(),
                },
                now(6),
            )
            .unwrap()
            .unwrap();
        store
            .change_session_goal(
                session,
                GoalChange::Settle(resumed.revision, GoalStatus::Complete, "verified".into()),
                now(7),
            )
            .unwrap();
        let events = store.load_session(session).unwrap();
        assert!(active_goal_for_run(SessionId::new(), "second", &events)
            .unwrap()
            .is_none());
        store
            .append(session, terminal("second", "succeeded"), now(8))
            .unwrap();
        let complete = store.session_goal(session).unwrap().unwrap();
        assert_eq!(complete.status, GoalStatus::Complete);
        assert_eq!(complete.detail.as_deref(), Some("verified"));
        assert_eq!(complete.elapsed_ms, 5);
    }

    #[test]
    fn durable_goal_rejects_stale_updates_and_both_directions_of_plan_conflict() {
        let test = tempfile::tempdir().unwrap();
        let path = test.path().join("goal-test.db");
        let db = Database::open(&path).unwrap();
        let store = EventStore::new(&db);
        let id = SessionId::new();
        let now = Timestamp::from_millis;
        store.create_session(id, None, now(1)).unwrap();
        let start = || GoalChange::Start {
            objective: "test".into(),
            run_id: "run-owned".into(),
        };
        store.set_session_plan_mode(id, true, now(2)).unwrap();
        assert!(store.change_session_goal(id, start(), now(3)).is_err());
        store.set_session_plan_mode(id, false, now(4)).unwrap();
        let goal = store
            .change_session_goal(id, start(), now(5))
            .unwrap()
            .unwrap();
        assert!(store.set_session_plan_mode(id, true, now(6)).is_err());
        let paused = store
            .change_session_goal(id, GoalChange::Pause(goal.revision), now(7))
            .unwrap()
            .unwrap();
        let reopened = Database::open(&path).unwrap();
        let reopened = EventStore::new(&reopened);
        assert_eq!(reopened.session_goal(id).unwrap(), Some(paused.clone()));
        assert_eq!(paused.elapsed_ms, 2);
        assert_eq!(
            reopened
                .change_session_goal(
                    id,
                    GoalChange::Settle(goal.revision, GoalStatus::Complete, "stale".into()),
                    now(8)
                )
                .unwrap(),
            Some(paused.clone())
        );
        reopened
            .change_session_goal(id, GoalChange::Clear(paused.revision), now(9))
            .unwrap();
        assert_eq!(store.session_goal(id).unwrap(), None);
        assert!(store.set_session_plan_mode(id, true, now(10)).is_ok());
    }
}
