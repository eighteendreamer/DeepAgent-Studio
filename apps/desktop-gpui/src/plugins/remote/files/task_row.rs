use super::transfer_view::{dir_label, file_label, percent};
use super::*;
use gpui_kit::component::ActiveTheme;
impl FileWorkspace {
    pub(super) fn task_row(&self, t: &TransferTask, cx: &Context<Self>) -> AnyElement {
        let progress = percent(&t.bytes, t.total.as_deref());
        let mut row = div()
            .id(format!("transfer-{}", t.id))
            .test_support()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(6.))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(crate::backend::file_ops::task_path(t))
            .child(format!(
                "{} · {} / {} B{} · {} B/s · 尝试 {}",
                crate::backend::file_ops::state_label(t.state),
                t.bytes,
                t.total.as_deref().unwrap_or("?"),
                progress.map(|p| format!(" · {p:.1}%")).unwrap_or_default(),
                t.speed_bps.as_deref().unwrap_or("—"),
                t.attempt
            ))
            .child(format!(
                "文件 {} / {} · 跳过 {}",
                t.completed_files,
                t.total_files.map(|v| v.to_string()).unwrap_or("?".into()),
                t.skipped_files
            ));
        if let Some(p) = progress {
            row = row.child(
                div().h(px(3.)).w_full().bg(cx.theme().secondary).child(
                    div()
                        .h_full()
                        .w(relative(p as f32 / 100.))
                        .bg(cx.theme().primary),
                ),
            );
        }
        if let Some(path) = &t.current_file {
            row = row.child(format!("当前：{path}"));
        }
        if let Some(e) = &t.error {
            row = row
                .child(
                    div()
                        .text_color(cx.theme().danger)
                        .child(format!("{}: {}", e.code, e.message)),
                )
                .children(e.cleanup_warnings.iter().map(|w| div().child(w.clone())));
            if let Some(path) = &e.destination_path {
                row = row.child(format!("目标：{path}"));
            }
            if let Some(path) = &e.relative_path {
                row = row.child(format!("失败文件：{path}"));
            }
        }
        if let Some(r) = &t.receipt {
            row = row
                .child(format!(
                    "{} · SHA256 {}",
                    if r.skipped { "已跳过" } else { "已校验" },
                    r.sha256
                ))
                .children(
                    r.destination_path
                        .iter()
                        .map(|s| div().child(format!("目标：{s}"))),
                )
                .children(r.cleanup_warnings.iter().map(|s| div().child(s.clone())));
        }
        if let Some(r) = &t.directory_receipt {
            row = row
                .child(format!(
                    "新建目录 {} · 重命名 {}",
                    r.created_directories, r.renamed_files
                ))
                .children(
                    r.destination_path
                        .iter()
                        .map(|s| div().child(format!("目标：{s}"))),
                )
                .children(r.cleanup_warnings.iter().map(|s| div().child(s.clone())));
        }
        if let Some(r) = &t.operation_receipt {
            for key in [
                "destinationPath",
                "path",
                "completedFiles",
                "totalBytes",
                "sha256",
            ] {
                if let Some(v) = r.get(key) {
                    row = row.child(format!(
                        "{}：{}",
                        receipt_label(key),
                        v.as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| v.to_string())
                    ));
                }
            }
        }
        if let Some(p) = &t.last_file_conflict {
            row = row.child(format!(
                "最近决策：{} · {}{}",
                p.pending.conflict.relative_path,
                file_label(p.decision.policy),
                if p.decision.apply_to_remaining_files {
                    "（应用剩余文件）"
                } else {
                    ""
                }
            ));
        }
        if let Some(p) = &t.last_directory_conflict {
            row = row.child(format!(
                "目录决策：{} · {}",
                p.pending.conflict.destination_path,
                dir_label(p.decision)
            ));
        }
        row.child(self.task_actions(t, cx))
            .child(self.conflict_controls(t, cx))
            .into_any_element()
    }
}
fn receipt_label(key: &str) -> &str {
    match key {
        "destinationPath" => "目标",
        "path" => "路径",
        "completedFiles" => "完成文件",
        "totalBytes" => "总字节",
        _ => key,
    }
}
