use super::*;
use crate::backend::file_ops::{self, Update};
use deepagent_app_core::file_transfer_service::TransferKind;
use deepagent_ssh::{DirectoryConflictPolicy as D, FileConflictPolicy as F, FileTransferDirection};
impl FileWorkspace {
    pub fn request(
        &mut self,
        left: bool,
        action: PanelAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() || self.decision.is_some() {
            return;
        }
        let result: backend::Result<Action> = (|| {
            let selected = |left: bool| {
                if left { &self.left } else { &self.right }
                    .read(cx)
                    .selection()
                    .ok_or("请等待读取目录完成")
            };
            match action {
                PanelAction::CopyRight | PanelAction::CopyLeft => {
                    let source = selected(matches!(action, PanelAction::CopyRight))?;
                    let destination = selected(matches!(action, PanelAction::CopyLeft))?;
                    if source.entries.is_empty() {
                        return Err("请先选择要复制的项目".into());
                    }
                    if source.entries.len() > 16 {
                        return Err("每批最多复制 16 项".into());
                    }
                    if source.entries.iter().any(|e| e.symlink) {
                        return Err("复制不自动跟随符号链接".into());
                    }
                    if source.endpoint == FileEndpoint::Local
                        && destination.endpoint == FileEndpoint::Local
                    {
                        return Err("本地到本地复制尚不支持，请选择 SSH 端点".into());
                    }
                    Ok(Action::Copy {
                        source,
                        destination,
                    })
                }
                _ => {
                    let s = selected(left)?;
                    let entry = s
                        .entries
                        .first()
                        .filter(|_| s.entries.len() == 1)
                        .ok_or("请选择一个项目")?;
                    let mut target = s.target()?;
                    target.path = entry.path.clone();
                    match action {
                        PanelAction::Properties => Ok(Action::Properties(target)),
                        PanelAction::Editor if !entry.directory && !entry.symlink => {
                            Ok(Action::Editor(target))
                        }
                        PanelAction::Extract if !entry.directory && !entry.symlink => {
                            Ok(Action::Extract {
                                target,
                                directory: s.cwd,
                            })
                        }
                        _ => Err("请选择普通文件".into()),
                    }
                }
            }
        })();
        match result {
            Ok(action) => self.open_operation(action, w, cx),
            Err(e) => crate::feedback::error(e, w, cx),
        }
    }
    pub fn open_operation(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || self.decision.is_some() {
            return;
        }
        self.modal_previous = w.focused(cx);
        let dialog = cx.new(|cx| OperationDialog::new(action, w, cx));
        cx.subscribe_in(&dialog, w, |p, _, _: &operations::Closed, w, cx| {
            p.dialog = None;
            p.restore_modal_focus(w, cx);
            cx.notify();
        })
        .detach();
        self.dialog = Some(dialog);
        cx.notify();
    }
    pub fn transfer(
        &mut self,
        direction: FileTransferDirection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = [&self.right, &self.left]
            .into_iter()
            .filter_map(|p| p.read(cx).selection())
            .find_map(|s| s.target().ok());
        match target {
            Some(target) => self.open_operation(Action::Transfer { target, direction }, w, cx),
            None => crate::feedback::error("请选择已连接的 SSH 端点", w, cx),
        }
    }
    pub fn applies(&self, task: &TransferTask, cx: &App) -> bool {
        [&self.left, &self.right]
            .iter()
            .any(|p| match &p.read(cx).endpoint {
                FileEndpoint::Ssh { connection_id } => file_ops::involves(task, connection_id),
                _ => false,
            })
    }
    pub fn apply_update(
        &mut self,
        result: backend::Result<Update>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.retired {
            return;
        }
        match result {
            Ok(update) => {
                let changed = self.observed
                    && update.tasks.iter().any(|t| {
                        t.state.terminal()
                            && self
                                .tasks
                                .iter()
                                .find(|old| old.id == t.id)
                                .is_none_or(|old| old.revision != t.revision)
                            && self.applies(t, cx)
                    });
                self.observed = true;
                self.tasks = update.tasks;
                self.editors = update.editors;
                self.queue_error = None;
                // A new nonce resets the scope checkbox. Never carry it across attempts.
                self.remaining.retain(|nonce| {
                    self.tasks.iter().any(|t| {
                        t.pending_file_conflict
                            .as_ref()
                            .is_some_and(|p| &p.id == nonce)
                    })
                });
                if changed {
                    self.dirty_listings = true;
                }
                self.refresh_changed(w, cx);
            }
            Err(e) => {
                if self.queue_error.as_ref() != Some(&e) && self.visible {
                    crate::feedback::error(e.clone(), w, cx);
                }
                self.queue_error = Some(e);
            }
        }
        if self.visible {
            cx.notify();
        }
    }
    pub fn refresh_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.visible || !self.dirty_listings {
            return;
        }
        self.dirty_listings = false;
        for p in [&self.left, &self.right] {
            p.update(cx, |p, cx| p.refresh(w, cx));
        }
    }
    pub fn queue_action(
        &mut self,
        work: impl FnOnce(&backend::Services) -> backend::Result<()> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.queue_busy {
            return;
        }
        self.queue_busy = true;
        self.queue_error = None;
        cx.notify();
        backend::run(w, cx, work, |p, r, w, cx| {
            p.queue_busy = false;
            match r {
                Ok(()) => p.close_decision(w, cx),
                Err(e) => {
                    p.queue_error = Some(e.clone());
                    crate::feedback::error(e, w, cx);
                }
            }
            cx.notify();
        });
    }
    pub fn cancel_task(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.queue_action(
            move |s| {
                s.async_runtime.block_on(async {
                    s.ext
                        .files()?
                        .queue
                        .cancel(&id)
                        .await
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
            },
            w,
            cx,
        );
    }
    pub fn clear(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.queue_action(
            |s| {
                s.async_runtime.block_on(async {
                    s.ext
                        .files()?
                        .queue
                        .clear_finished()
                        .await
                        .map_err(|e| e.to_string())
                })
            },
            w,
            cx,
        );
    }
    pub fn choose_decision(&mut self, decision: Decision, w: &mut Window, cx: &mut Context<Self>) {
        if self.queue_busy || self.decision.is_some() || self.dialog.is_some() {
            return;
        }
        let confirmation = match &decision {
            Decision::File(_, r) => r.decision.policy == F::Replace,
            Decision::Directory(_, r) => r.decision == D::Replace,
            Decision::Retry(_, f, d) => *f == F::Replace || (*f == F::KeepBoth && *d == D::Merge),
            Decision::Editor(_, action) => !matches!(*action, "pause" | "resume"),
        };
        if !confirmation {
            self.dispatch_decision(decision, w, cx);
            return;
        }
        if let Decision::Editor(id, _) = &decision {
            if let Some(e) = self.editors.iter().find(|e| &e.id == id) {
                self.decision_path
                    .update(cx, |s, cx| s.set_value(e.remote_path.clone(), w, cx));
            }
        }
        self.decision = Some(decision);
        self.decision_open = true;
        self.modal_previous = w.focused(cx);
        self.decision_focus.focus(w, cx);
        cx.notify();
    }
    pub fn execute_decision(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.decision_open {
            return;
        }
        let Some(d) = self.decision.clone() else {
            return;
        };
        self.dispatch_decision(d, w, cx);
    }
    fn dispatch_decision(&mut self, d: Decision, w: &mut Window, cx: &mut Context<Self>) {
        if let Decision::Editor(id, action) = d {
            let path = self.decision_path.read(cx).value().to_string();
            self.resolve_editor(id, action, path, w, cx);
            return;
        }
        self.queue_action(
            move |s| {
                s.async_runtime.block_on(async {
                    let files = s.ext.files()?;
                    match d {
                        Decision::File(id, response) => files
                            .queue
                            .resolve_file_conflict(&id, response)
                            .await
                            .map(|_| ())
                            .map_err(|e| e.to_string()),
                        Decision::Directory(id, response) => files
                            .queue
                            .resolve_directory_conflict(&id, response)
                            .await
                            .map(|_| ())
                            .map_err(|e| e.to_string()),
                        Decision::Retry(id, file, directory) => {
                            let task = files
                                .queue
                                .snapshot()
                                .await
                                .map_err(|e| e.to_string())?
                                .into_iter()
                                .find(|t| t.id == id)
                                .ok_or("任务不存在")?;
                            let policy = task
                                .request
                                .as_transfer()
                                .filter(|r| r.kind == TransferKind::Directory)
                                .map(|_| directory);
                            files
                                .queue
                                .retry_with_policies(&id, file, policy)
                                .await
                                .map(|_| ())
                                .map_err(|e| e.to_string())
                        }
                        Decision::Editor(..) => unreachable!("editor decisions are handled above"),
                    }
                })
            },
            w,
            cx,
        );
    }
    pub fn retry(
        &mut self,
        t: &TransferTask,
        file: F,
        dir: D,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_decision(Decision::Retry(t.id.clone(), file, dir), w, cx);
    }
    pub fn restore_modal_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.modal_previous.take() {
            focus.focus(w, cx);
        }
    }
    pub fn close_decision(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.queue_busy || !self.decision_open {
            return;
        }
        self.decision_open = false;
        self.restore_modal_focus(w, cx);
        use arc_gpui::tokens::ActiveArcTheme as _;
        let delay = cx.arc_theme().motion.duration.fast;
        cx.spawn_in(w, async move |p, cx| {
            cx.background_executor().timer(delay).await;
            let _ = p.update(cx, |p, cx| {
                p.decision = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
