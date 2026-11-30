use super::transfer_view::{dir_label, file_label};
use super::*;
use deepagent_app_core::file_transfer_service::{
    ConflictResponse, TransferKind, TransferState as S,
};
use deepagent_ssh::{DirectoryConflictPolicy as D, FileConflictDecision, FileConflictPolicy as F};
impl FileWorkspace {
    pub(super) fn task_actions(&self, t: &TransferTask, cx: &Context<Self>) -> AnyElement {
        let mut actions = div().flex().flex_wrap().gap_1();
        if matches!(t.state, S::Queued | S::Running) {
            let id = t.id.clone();
            actions =
                actions
                    .child(self.small(format!("cancel-{}", t.id), "取消").on_click(
                        cx.listener(move |p, _, w, cx| p.cancel_task(id.clone(), w, cx)),
                    ));
        }
        if t.request.as_transfer().is_some() && matches!(t.state, S::Failed | S::Cancelled) {
            let task = t.clone();
            actions = actions.child(
                self.small(format!("retry-{}", t.id), "重试（目录合并）")
                    .on_click(
                        cx.listener(move |p, _, w, cx| p.retry(&task, F::Ask, D::Merge, w, cx)),
                    ),
            );
            if t.error.as_ref().is_some_and(|e| e.code == "conflict") {
                let directory = t
                    .request
                    .as_transfer()
                    .is_some_and(|r| r.kind == TransferKind::Directory)
                    && t.error.as_ref().is_none_or(|e| e.relative_path.is_none());
                for policy in [F::Skip, F::KeepBoth, F::Replace] {
                    if directory && policy == F::Replace {
                        continue;
                    }
                    let task = t.clone();
                    let dir = if directory {
                        match policy {
                            F::Skip => D::Skip,
                            F::KeepBoth => D::KeepBoth,
                            _ => D::Merge,
                        }
                    } else {
                        D::Merge
                    };
                    actions = actions.child(
                        self.small(format!("retry-{}-{policy:?}", t.id), file_label(policy))
                            .on_click(
                                cx.listener(move |p, _, w, cx| p.retry(&task, policy, dir, w, cx)),
                            ),
                    );
                }
            }
        }
        actions.into_any_element()
    }
    pub(super) fn conflict_controls(&self, t: &TransferTask, cx: &Context<Self>) -> AnyElement {
        let mut row = div().flex().flex_col().gap_1();
        if let Some(pending) = &t.pending_file_conflict {
            let nonce = pending.id.clone();
            row = row
                .child(format!(
                    "等待文件冲突决策：{} → {} · {} B",
                    pending.conflict.relative_path,
                    pending.conflict.destination_path,
                    pending.conflict.source_size
                ))
                .child(
                    arc_gpui::ui::Checkbox::new(format!("scope-{nonce}"))
                        .label("应用到本任务剩余文件冲突")
                        .checked(self.remaining.contains(&nonce))
                        .disabled(self.queue_busy)
                        .on_checked_change(cx.listener(move |p, v, _, cx| {
                            if *v == arc_gpui::ui::CheckboxState::Checked {
                                p.remaining.insert(nonce.clone());
                            } else {
                                p.remaining.remove(&nonce);
                            }
                            cx.notify();
                        })),
                );
            let mut buttons = div().flex().gap_1();
            for policy in [F::Skip, F::KeepBoth, F::Replace] {
                let decision = Decision::File(
                    t.id.clone(),
                    ConflictResponse {
                        version: pending.version,
                        id: pending.id.clone(),
                        attempt: pending.attempt,
                        decision: FileConflictDecision {
                            policy,
                            apply_to_remaining_files: self.remaining.contains(&pending.id),
                        },
                    },
                );
                buttons = buttons.child(
                    self.small(
                        format!("file-conflict-{}-{policy:?}", t.id),
                        file_label(policy),
                    )
                    .on_click(
                        cx.listener(move |p, _, w, cx| p.choose_decision(decision.clone(), w, cx)),
                    ),
                );
            }
            row = row.child(buttons);
        }
        if let Some(pending) = &t.pending_directory_conflict {
            row = row.child(format!(
                "等待目录冲突决策：{} · {} 文件 · {} B",
                pending.conflict.destination_path,
                pending.conflict.total_files,
                pending.conflict.total_bytes
            ));
            let mut buttons = div().flex().gap_1();
            for policy in [D::Skip, D::Merge, D::KeepBoth, D::Replace] {
                let decision = Decision::Directory(
                    t.id.clone(),
                    ConflictResponse {
                        version: pending.version,
                        id: pending.id.clone(),
                        attempt: pending.attempt,
                        decision: policy,
                    },
                );
                buttons = buttons.child(
                    self.small(
                        format!("directory-conflict-{}-{policy:?}", t.id),
                        dir_label(policy),
                    )
                    .on_click(
                        cx.listener(move |p, _, w, cx| p.choose_decision(decision.clone(), w, cx)),
                    ),
                );
            }
            row = row.child(buttons);
        }
        row.into_any_element()
    }
}
