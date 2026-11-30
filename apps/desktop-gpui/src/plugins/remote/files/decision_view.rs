use super::transfer_view::{dir_label, editor_label, file_label};
use super::*;
use deepagent_ssh::{DirectoryConflictPolicy as D, FileConflictPolicy as F};
impl FileWorkspace {
    pub fn decision_dialog(&self, cx: &Context<Self>) -> AnyElement {
        let Some(decision) = &self.decision else {
            return div().into_any_element();
        };
        let (title, message) = match decision {
            Decision::File(id, r) => (
                file_label(r.decision.policy),
                format!(
                    "{}{}",
                    self.tasks
                        .iter()
                        .find(|t| &t.id == id)
                        .and_then(|t| t.pending_file_conflict.as_ref())
                        .map(|p| p.conflict.destination_path.as_str())
                        .unwrap_or("冲突已更新，请关闭后重新选择"),
                    if r.decision.policy == F::Replace && r.decision.apply_to_remaining_files {
                        "；确认覆盖本任务剩余同名文件。"
                    } else if r.decision.policy == F::Replace {
                        "；确认覆盖此文件。"
                    } else {
                        ""
                    }
                ),
            ),
            Decision::Directory(id, r) => (
                dir_label(r.decision),
                format!(
                    "{}{}",
                    self.tasks
                        .iter()
                        .find(|t| &t.id == id)
                        .and_then(|t| t.pending_directory_conflict.as_ref())
                        .map(|p| p.conflict.destination_path.as_str())
                        .unwrap_or("冲突已更新，请关闭后重新选择"),
                    if r.decision == D::Replace {
                        "；整个目标目录将被替换，目标独有文件也会移除。"
                    } else {
                        ""
                    }
                ),
            ),
            Decision::Retry(id, f, d) => (
                "重试任务",
                format!(
                    "{} · 文件：{} · 目录：{}",
                    self.tasks
                        .iter()
                        .find(|t| &t.id == id)
                        .map(crate::backend::file_ops::task_path)
                        .unwrap_or_default(),
                    file_label(*f),
                    dir_label(*d)
                ),
            ),
            Decision::Editor(id, a) => (
                editor_label(a),
                format!(
                    "{}{}",
                    self.editors
                        .iter()
                        .find(|e| &e.id == id)
                        .map(|e| e.remote_path.as_str())
                        .unwrap_or(""),
                    match *a {
                        "reload" => "；本地未回传修改将被远程版本覆盖。",
                        "overwrite" => "；确认将本地修改回传并覆盖当前远程版本。",
                        "close" => "；停止监听，保留本地恢复文件。",
                        _ => "",
                    }
                ),
            ),
        };
        let weak = cx.entity().downgrade();
        arc_controls::Dialog::new(
            "files-decision-dialog",
            title,
            div()
                .text_sm()
                .child(message)
                .when(matches!(decision, Decision::Editor(_, "save_as")), |d| {
                    d.child(arc_controls::CompactInput::new(
                        "editor-save-as",
                        "远程绝对路径",
                        &self.decision_path,
                    ))
                })
                .when(matches!(decision, Decision::Editor(_, "close")), |d| {
                    if let Decision::Editor(id, _) = decision {
                        d.children(
                            self.editors
                                .iter()
                                .filter(|e| &e.id == id)
                                .map(|e| div().child(format!("恢复路径：{}", e.local_path))),
                        )
                    } else {
                        d
                    }
                }),
            self.decision_focus.clone(),
            move |w, cx| {
                let _ = weak.update(cx, |p, cx| {
                    p.close_decision(w, cx);
                });
            },
        )
        .width(600.)
        .open(self.decision_open)
        .busy(self.queue_busy)
        .footer(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    self.small("files-decision-cancel".into(), "取消")
                        .disabled(self.queue_busy || !self.decision_open)
                        .on_click(cx.listener(|p, _, w, cx| p.close_decision(w, cx))),
                )
                .child(
                    self.small("files-decision-confirm".into(), "确认")
                        .disabled(self.queue_busy || !self.decision_open)
                        .on_click(cx.listener(|p, _, w, cx| p.execute_decision(w, cx))),
                ),
        )
        .into_any_element()
    }
}
