use super::*;
use gpui_kit::component::ActiveTheme;
impl FileWorkspace {
    pub fn resolve_editor(
        &mut self,
        id: String,
        action: &'static str,
        path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.queue_busy {
            return;
        }
        self.queue_busy = true;
        cx.notify();
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime.block_on(async {
                    s.ext
                        .files()?
                        .editor
                        .resolve(&id, action, (action == "save_as").then_some(path))
                        .await
                })
            },
            move |p, r, w, cx| {
                p.queue_busy = false;
                match r {
                    Ok(session) => {
                        p.close_decision(w, cx);
                        if action == "close" {
                            crate::feedback::success(
                                format!("已停止监听，本地恢复文件保留：{}", session.local_path),
                                w,
                                cx,
                            );
                            p.editors.retain(|e| e.id != session.id);
                        } else if let Some(e) = p.editors.iter_mut().find(|e| e.id == session.id) {
                            *e = session;
                        }
                    }
                    Err(e) => {
                        p.queue_error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
                cx.notify();
            },
        );
    }
    pub fn editor_sessions(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .id("file-editor-sessions")
            .max_h(px(150.))
            .overflow_y_scroll()
            .flex_shrink_0()
            .text_xs()
            .children(self.editors.iter().map(|e| {
                let mut row = div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .py_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(format!(
                        "外部编辑 · {} · {}",
                        e.remote_path,
                        editor_state(&e.state)
                    ))
                    .child(format!("恢复路径：{}", e.local_path));
                if let Some(error) = &e.error {
                    row = row.child(div().text_color(cx.theme().danger).child(error.clone()));
                }
                let path = e.local_path.clone();
                let mut actions = div().flex().flex_wrap().gap_1().child(
                    self.small(format!("editor-copy-{}", e.id), "复制恢复路径")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))
                        })),
                );
                for action in [
                    if e.auto_upload { "pause" } else { "resume" },
                    "reload",
                    "save_as",
                    "overwrite",
                    "close",
                ] {
                    let decision = Decision::Editor(e.id.clone(), action);
                    actions = actions.child(
                        self.small(
                            format!("editor-{}-{action}", e.id),
                            super::transfer_view::editor_label(action),
                        )
                        .disabled(self.queue_busy || e.task_id.is_some() || e.state == "resolving")
                        .on_click(cx.listener(move |p, _, w, cx| {
                            p.choose_decision(decision.clone(), w, cx)
                        })),
                    );
                }
                row.child(actions)
            }))
            .into_any_element()
    }
}
fn editor_state(s: &str) -> &str {
    match s {
        "watching" => "监听中",
        "paused" => "已暂停",
        "uploading" => "回传中",
        "conflict" => "远程冲突",
        "resolving" => "处理中",
        _ => s,
    }
}
