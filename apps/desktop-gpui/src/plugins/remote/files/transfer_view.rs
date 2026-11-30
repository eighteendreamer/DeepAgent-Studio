use super::*;
use arc_controls::{Button, ButtonSize, ButtonVariant};
use deepagent_ssh::{DirectoryConflictPolicy as D, FileConflictPolicy as F, FileTransferDirection};
use gpui_kit::component::ActiveTheme;
impl FileWorkspace {
    pub fn small(&self, id: String, label: impl Into<SharedString>) -> Button {
        Button::new(id)
            .label(label)
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Secondary)
            .disabled(self.queue_busy)
    }
    pub fn transfers(&self, cx: &Context<Self>) -> AnyElement {
        let tasks = self
            .tasks
            .iter()
            .filter(|t| self.applies(t, cx))
            .collect::<Vec<_>>();
        div()
            .flex_shrink_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .py_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.small(
                            "files-transfer-toggle".into(),
                            format!(
                                "传输任务 ({}) {}",
                                tasks.len(),
                                if self.expanded { "▾" } else { "▸" }
                            ),
                        )
                        .on_click(cx.listener(|p, _, _, cx| {
                            p.expanded = !p.expanded;
                            cx.notify();
                        })),
                    )
                    .child(self.small("files-upload".into(), "上传").on_click(
                        cx.listener(|p, _, w, cx| p.transfer(FileTransferDirection::Upload, w, cx)),
                    ))
                    .child(
                        self.small("files-download".into(), "下载")
                            .on_click(cx.listener(|p, _, w, cx| {
                                p.transfer(FileTransferDirection::Download, w, cx)
                            })),
                    )
                    .child(
                        self.small("files-clear-transfers".into(), "清理已结束")
                            .on_click(cx.listener(|p, _, w, cx| p.clear(w, cx))),
                    ),
            )
            .when_some(self.queue_error.as_ref(), |d, e| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(e.clone()),
                )
            })
            .when(self.expanded, |d| {
                d.child(
                    div()
                        .id("files-transfer-list")
                        .test_support()
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .text_xs()
                        .when(tasks.is_empty(), |d| d.child("暂无传输任务"))
                        .children(tasks.into_iter().rev().map(|t| self.task_row(t, cx))),
                )
            })
            .into_any_element()
    }
}

pub(super) fn editor_label(action: &str) -> &'static str {
    match action {
        "pause" => "暂停回传",
        "resume" => "恢复自动回传",
        "overwrite" => "覆盖远程",
        "save_as" => "另存为",
        "reload" => "重新下载",
        "close" => "关闭编辑",
        _ => "外部编辑",
    }
}
pub(super) fn file_label(p: F) -> &'static str {
    match p {
        F::Ask => "询问",
        F::Skip => "跳过",
        F::KeepBoth => "保留两者",
        F::Replace => "覆盖",
    }
}
pub(super) fn dir_label(p: D) -> &'static str {
    match p {
        D::Ask => "询问",
        D::Skip => "跳过目录",
        D::KeepBoth => "保留两个目录",
        D::Merge => "合并目录",
        D::Replace => "替换整个目录",
    }
}
pub(super) fn percent(bytes: &str, total: Option<&str>) -> Option<f64> {
    let total = total?.parse::<u64>().ok()?;
    let bytes = bytes.parse::<u64>().ok()?;
    if total == 0 {
        None
    } else {
        Some((bytes as f64 / total as f64 * 100.).clamp(0., 100.))
    }
}
