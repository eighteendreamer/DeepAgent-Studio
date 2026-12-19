//! Session title generation from conversation history.
//!
//! Post-run titles retain an explicit parent and settle through the same
//! physical-call budget/accounting boundary as other run-owned consumers.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use deepagent_core::clock::{Clock, SystemClock};
use deepagent_core::error::{CoreError, Result};
use deepagent_core::id::SessionId;
use deepagent_core::message::Role;
use deepagent_models::transport::HttpTransport;
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::run_store::RunStore;
use deepagent_persistence::Database;

use crate::call_usage::{RunCallUsageOwner, SideModelCall};
use crate::cost_service::CostService;
use crate::input_runtime::history_text_turns;
use crate::settings::SettingsService;

const SESSION_TITLE_SYSTEM_PROMPT: &str = concat!(
    "You generate concise conversation titles for a coding assistant session.\n",
    "Return only the title text.\n",
    "Do not use quotes, markdown, numbering, or any explanation.\n",
    "Use the user's language when possible.\n",
    "Focus on the user's concrete task or goal, not greetings or assistant boilerplate.\n",
    "Keep it short and specific."
);

// Local policy for optional post-run work, not a provider capability.
const TITLE_TIMEOUT: Duration = Duration::from_secs(20);

// Local Unicode character limits on the transcript only. Keep a separate
// allowance for each user goal so an earlier answer cannot crowd it out.
const TITLE_USER_TURNS: usize = 3;
const TITLE_USER_CHARS: usize = 240;
const TITLE_ASSISTANT_CHARS: usize = 128;

fn title_transcript<'a>(turns: impl Iterator<Item = (Role, &'a str)>) -> String {
    const ASSISTANT: &str = "\nAssistant: ";
    let mut transcript = String::new();
    let mut users = 0;
    let mut remaining = TITLE_ASSISTANT_CHARS;
    for (role, text) in turns {
        let limit = match role {
            Role::User => {
                if users > 0 {
                    transcript.push('\n');
                }
                transcript.push_str("User: ");
                users += 1;
                TITLE_USER_CHARS
            }
            Role::Assistant if users > 0 && remaining > ASSISTANT.len() => {
                transcript.push_str(ASSISTANT);
                remaining -= ASSISTANT.len();
                remaining
            }
            _ => continue,
        };
        let mut chars = text.trim().chars();
        let start = transcript.len();
        transcript.extend(chars.by_ref().take(limit));
        if chars.next().is_some() {
            transcript.pop();
            transcript.push('…');
        }
        if role == Role::Assistant {
            remaining -= transcript[start..].chars().count();
        }
        if users == TITLE_USER_TURNS {
            break;
        }
    }
    transcript
}

/// Generate and persist an AI title for a session when it is still
/// untitled. Intended for post-run refinement: if the user renames the
/// session before generation finishes, the second title check prevents the
/// auto title from overwriting the explicit one.
/// `parent_run` pins attribution across concurrent continuations. Legacy
/// callers without a run ID require a unique persisted run; no run means no
/// dispatch rather than an unowned paid request.
pub async fn generate_session_title(
    db: &Arc<Database>,
    settings_svc: &SettingsService,
    transport: Arc<dyn HttpTransport>,
    session_id: &str,
    parent_run_id: Option<&str>,
    cost: Option<Arc<CostService>>,
) -> Result<Option<String>> {
    let id = SessionId::from_str(session_id)
        .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
    let store = EventStore::new(db);
    let Some(record) = store.get_session(id)? else {
        return Err(CoreError::not_found(format!("session {session_id}")));
    };
    // Explicit close is a local lifecycle control, never an occasion to start
    // a post-run model request or change the closed conversation's metadata.
    if record.ended_at.is_some() {
        return Ok(None);
    }
    if record
        .title
        .as_deref()
        .map(|title| !title.trim().is_empty())
        .unwrap_or(false)
    {
        return Ok(None);
    }

    let transcript = title_transcript(history_text_turns(&store.load_session(id)?));
    if transcript.is_empty() {
        return Ok(None);
    }

    // The desktop knows the exact completed run. The legacy session-only seam
    // may infer a parent only when it is unique, never by guessing latest amid
    // concurrent/multiple runs. Imported history without provenance stays local.
    let runs = RunStore::new(db);
    let parent = match parent_run_id {
        Some(run_id) => runs
            .get(run_id)?
            .ok_or_else(|| CoreError::not_found("session title parent run"))?,
        None => {
            let candidates = runs.list_for_session(session_id)?;
            match candidates.as_slice() {
                [] => return Ok(None),
                [parent] => parent.clone(),
                _ => {
                    return Err(CoreError::invalid(
                        "session title requires an explicit parent run",
                    ))
                }
            }
        }
    };
    if parent.session_id != session_id {
        return Err(CoreError::invalid("session title parent session mismatch"));
    }
    if parent.terminal_kind.as_deref() != Some("succeeded") || parent.finished_at.is_none() {
        return Ok(None);
    }
    if let Some(cost) = &cost {
        if !cost.allows_optional_request()? {
            tracing::debug!(%session_id, run_id = %parent.id, "session title skipped: budget exhausted");
            return Ok(None);
        }
    }
    let events: Arc<dyn deepagent_runtime::RuntimeEventSink> =
        Arc::new(deepagent_runtime::NullEventSink);
    let owner = RunCallUsageOwner {
        db: db.clone(),
        cost,
        session_id: session_id.into(),
        run_id: parent.id,
        events: Arc::downgrade(&events),
    };

    let selection =
        crate::model_runtime::select_run_model(settings_svc, transport, None, None, None)?;
    let client = selection.client;
    let model = selection.model;
    let effort = crate::model_runtime::auxiliary_reasoning_effort(&client, &model);

    let mut request = deepagent_models::chat::ResponseRequest::with_instructions_and_user_input(
        model.clone(),
        SESSION_TITLE_SYSTEM_PROMPT,
        format!("Create a short conversation title from this transcript:\n\n{transcript}"),
    )
    .streaming()
    .with_max_output_tokens(48);
    request.reasoning_effort = effort;
    let mut call = SideModelCall::start(Some(&owner), "session_title", &model)?;
    let response =
        match tokio::time::timeout(TITLE_TIMEOUT, call.stream_response(&client, request, None))
            .await
        {
            Ok(response) => response?,
            Err(_) => {
                call.finish("timed_out")?;
                return Err(CoreError::other("session title generation timed out"));
            }
        };
    let accepted: Result<_> = (|| {
        let Some(title) = normalize_generated_session_title(&response.output_text_projection())
        else {
            return Ok((None, "empty"));
        };
        let current = store.get_session(id)?;
        if current
            .as_ref()
            .and_then(|session| session.title.as_deref())
            .is_some_and(|title| !title.trim().is_empty())
        {
            return Ok((None, "superseded"));
        }
        if !store.rename_session(id, Some(&title), SystemClock.now())? {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }
        Ok((Some(title), "applied"))
    })();
    call.finish(
        accepted
            .as_ref()
            .map(|(_, outcome)| *outcome)
            .unwrap_or("failed"),
    )?;
    accepted.map(|(title, _)| title)
}

fn normalize_generated_session_title(raw: &str) -> Option<String> {
    let mut title = raw.trim().replace(['\r', '\n'], " ");
    for prefix in ["Title:", "title:", "标题：", "标题:"] {
        if let Some(stripped) = title.strip_prefix(prefix) {
            title = stripped.trim().to_string();
            break;
        }
    }
    title = title
        .trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '\u{201c}' | '\u{201d}' | '\u{2018}' | '\u{2019}'
            )
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() {
        return None;
    }
    let max_chars = 48usize;
    let normalized = if title.chars().count() > max_chars {
        let mut truncated = title.chars().take(max_chars).collect::<String>();
        truncated = truncated
            .trim()
            .trim_end_matches([':', '-', ' ', '，', '。'])
            .to_string();
        truncated
    } else {
        title
    };
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::{Assistant, User};

    #[test]
    fn p43_title_preserves_short_history_and_stops_at_third_user() {
        let text = title_transcript(
            [
                (Assistant, "before"),
                (User, " 你好 "),
                (Assistant, "Hi"),
                (User, "修复构建"),
                (Assistant, "OK"),
                (User, "再测试"),
                (Assistant, "after"),
                (User, "fourth"),
            ]
            .into_iter(),
        );
        assert_eq!(
            text,
            "User: 你好\nAssistant: Hi\nUser: 修复构建\nAssistant: OK\nUser: 再测试"
        );
        assert!(title_transcript([(Assistant, "orphan")].into_iter()).is_empty());
    }

    #[test]
    fn p43_title_bounds_unicode_and_reserves_later_goals() {
        let long = "文🦀".repeat(2000);
        let text = title_transcript(
            [
                (User, long.as_str()),
                (Assistant, "one"),
                (Assistant, long.as_str()),
                (Assistant, "overflow"),
                (User, "second"),
                (User, "third"),
            ]
            .into_iter(),
        );
        assert_eq!(
            text.lines().next().unwrap().chars().count(),
            "User: ".len() + TITLE_USER_CHARS
        );
        assert!(text.ends_with("…\nUser: second\nUser: third"));
        assert_eq!(
            text.chars().count(),
            "User: \nUser: second\nUser: third".len() + TITLE_USER_CHARS + TITLE_ASSISTANT_CHARS
        );
    }
}
