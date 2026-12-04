//! Desktop delivery adapter. Pending input uses AppCore documents; execution,
//! permissions, cancellation and replay use the existing ChatService pipeline.
use super::*;
use deepagent_app_core::chat_service::{FollowUpQueue, FollowUpRequest};
use std::collections::HashMap;

const EVENT: &str = "composer://follow-ups";
#[derive(Default)]
pub(super) struct FollowUps {
    owners: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    ready: tokio::sync::OnceCell<()>,
}

async fn initialize(app: &tauri::AppHandle) -> Result<(), String> {
    app.state::<FollowUps>()
        .ready
        .get_or_try_init(|| async {
            let chat = app.state::<AppState>().chat.clone();
            run_blocking(move || chat.recover_follow_ups().map_err(|e| e.to_string())).await
        })
        .await
        .map(|_| ())
}

fn publish(app: &tauri::AppHandle, session: &str, queue: &FollowUpQueue) {
    if let Err(error) = app.emit(
        EVENT,
        serde_json::json!({"session_id":session,"queue":queue}),
    ) {
        eprintln!("pending input notification failed: {error}");
    }
}

async fn publish_current(app: &tauri::AppHandle, session: &str) {
    let chat = app.state::<AppState>().chat.clone();
    let target = session.to_owned();
    match run_blocking(move || chat.follow_up_queue(&target).map_err(|e| e.to_string())).await {
        Ok(queue) => publish(app, session, &queue),
        Err(error) => eprintln!("pending input snapshot failed: {error}"),
    }
}

#[tauri::command]
pub(super) async fn follow_up_list(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    session_id: String,
) -> Result<FollowUpQueue, String> {
    initialize(&app).await?;
    let chat = state.chat.clone();
    run_blocking(move || chat.follow_up_queue(&session_id).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub(super) async fn follow_up_submit(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    request: FollowUpRequest,
) -> Result<FollowUpQueue, String> {
    initialize(&app).await?;
    let chat = state.chat.clone();
    let session = session_id.clone();
    let queue = run_blocking(move || {
        chat.enqueue_follow_up(&session, request)
            .map_err(|e| e.to_string())
    })
    .await?;
    publish(&app, &session_id, &queue);
    wake(&app, &session_id);
    Ok(queue)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    Pause,
    Resume,
    Remove { id: String },
    BeginEdit { id: String },
    CancelEdit { id: String },
    Edit { id: String, prompt: String },
    Guide { id: String },
    Retry { id: String },
}

#[tauri::command]
pub(super) async fn follow_up_control(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    action: Action,
) -> Result<FollowUpQueue, String> {
    initialize(&app).await?;
    let chat = state.chat.clone();
    let session = session_id.clone();
    let queue = run_blocking(move || {
        match action {
            Action::Pause => chat.pause_follow_ups(&session),
            Action::Resume => chat.resume_follow_ups(&session),
            Action::Remove { id } => chat.remove_follow_up(&session, &id),
            Action::BeginEdit { id } => chat.begin_follow_up_edit(&session, &id),
            Action::CancelEdit { id } => chat.cancel_follow_up_edit(&session, &id),
            Action::Edit { id, prompt } => chat.edit_follow_up(&session, &id, &prompt),
            Action::Guide { id } => chat.guide_follow_up(&session, &id),
            Action::Retry { id } => chat.retry_follow_up(&session, &id),
        }
        .map_err(|e| e.to_string())?;
        chat.follow_up_queue(&session).map_err(|e| e.to_string())
    })
    .await?;
    publish(&app, &session_id, &queue);
    wake(&app, &session_id);
    Ok(queue)
}

pub(super) fn wake(app: &tauri::AppHandle, session: &str) {
    let service = app.state::<FollowUps>();
    let owner = {
        let mut owners = service.owners.lock().unwrap_or_else(|p| p.into_inner());
        owners.retain(|_, owner| owner.strong_count() > 0);
        let owner = owners
            .get(session)
            .and_then(std::sync::Weak::upgrade)
            .unwrap_or_else(|| Arc::new(tokio::sync::Mutex::new(())));
        owners.insert(session.into(), Arc::downgrade(&owner));
        owner
    };
    let app = app.clone();
    let session = session.to_owned();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = initialize(&app).await {
            eprintln!("pending input recovery failed: {error}");
            return;
        }
        let guard = owner.lock_owned().await;
        let chat = app.state::<AppState>().chat.clone();
        let claimant = chat.clone();
        let target = session.clone();
        let request = match run_blocking(move || {
            claimant.claim_follow_up(&target).map_err(|e| e.to_string())
        })
        .await
        {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(error) => {
                eprintln!("pending input claim failed: {error}");
                return;
            }
        };
        let admission = chat.clone();
        let target = session.clone();
        let input = request.clone();
        let prepared = run_blocking(move || {
            admission
                .admit_follow_up_run(&target, &input)
                .map_err(|e| e.to_string())
        })
        .await;
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let failed = chat.clone();
                let target = session.clone();
                let id = request.id.clone();
                if let Err(error) = run_blocking(move || {
                    failed
                        .finish_follow_up(&target, &id, false, Some(error))
                        .map_err(|e| e.to_string())
                })
                .await
                {
                    eprintln!("pending input failure persistence failed: {error}");
                }
                publish_current(&app, &session).await;
                return;
            }
        };
        publish_current(&app, &session).await;
        drop(guard);
        let run_id = request.run_id();
        let event_app = app.clone();
        let approval_app = app.clone();
        let event_run = run_id.clone();
        let approval_run = run_id.clone();
        let notifier = app.state::<AppState>().run_events.clone();
        let result = chat
            .run_prepared_follow_up(
                prepared,
                &session,
                request,
                move |event| {
                    let _ = event_app.emit(
                        "chat://event",
                        RunEventEnvelope {
                            run_id: event_run.clone(),
                            payload: event,
                        },
                    );
                    notifier.bump();
                },
                move |approval| {
                    desktop_notifications::notify(
                        &approval_app,
                        desktop_notifications::Notice::Permission,
                    );
                    let _ = approval_app.emit(
                        "chat://approval",
                        RunEventEnvelope {
                            run_id: approval_run.clone(),
                            payload: approval,
                        },
                    );
                },
            )
            .await;
        let (cancelled, failure) = run_terminal_outcome(&chat, &run_id);
        let status = if cancelled {
            "cancelled"
        } else if result.is_err() || failure.is_some() {
            "failed"
        } else {
            "completed"
        };
        boundary(&app, &session, &run_id, status == "completed").await;
        app.state::<AppState>().run_events.bump();
        desktop_notifications::completion(&app, status);
        let _ = app.emit(
            "session://completed",
            SessionCompletedPayload {
                run_id,
                session_id: Some(session.clone()),
                status: status.into(),
                error: result.err().map(|e| e.to_string()).or(failure),
            },
        );
        wake(&app, &session);
    });
}

pub(super) async fn boundary(app: &tauri::AppHandle, session: &str, run_id: &str, succeeded: bool) {
    if let Err(error) = initialize(app).await {
        eprintln!("pending input recovery failed: {error}");
        return;
    }
    let chat = app.state::<AppState>().chat.clone();
    let target = session.to_owned();
    let run_id = run_id.to_owned();
    match run_blocking(move || {
        chat.follow_up_run_finished(&target, &run_id, succeeded)
            .map_err(|e| e.to_string())?;
        chat.follow_up_queue(&target).map_err(|e| e.to_string())
    })
    .await
    {
        Ok(queue) => publish(app, session, &queue),
        Err(error) => eprintln!("pending input completion persistence failed: {error}"),
    }
}
