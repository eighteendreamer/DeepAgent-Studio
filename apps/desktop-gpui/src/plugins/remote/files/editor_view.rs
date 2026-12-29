use super::*;
use crate::feedback::{copy_progress, copy_text, COPY_HOLD};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use arc_gpui::{motion::motion_now, tokens::Typography};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
};

#[derive(Default)]
struct RecoveryCopy {
    success: Option<bool>,
    changed: f64,
    expiry: Option<Task<()>>,
}

pub(super) fn copy_button(id: &str, path: &str, window: &mut Window, cx: &mut App) -> Button {
    const LABEL: &str = "复制恢复路径";
    let state = window.use_keyed_state(format!("copy-result-{id}"), cx, |_, _| {
        RecoveryCopy::default()
    });
    let (success, changed) = (state.read(cx).success, state.read(cx).changed);
    let mix = match success {
        None => 0.,
        Some(true) if state.read(cx).expiry.is_none() => 1. - copy_progress(changed, window, cx),
        Some(_) => copy_progress(changed, window, cx),
    };
    let (icon, color, status) = match success {
        Some(false) => (IconName::CircleX, cx.theme().danger, "复制失败，请重试"),
        _ => (IconName::Check, cx.theme().success, "路径已复制"),
    };
    let path = path.to_owned();
    let face = || {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
    };
    Button::new(format!("editor-copy-{id}"))
        .size(ButtonSize::Sm)
        .variant(ButtonVariant::Secondary)
        .accessibility_label(if mix > 0. { status } else { LABEL })
        .child(
            div()
                .relative()
                // Always measure the original label, including during the return transition.
                .child(div().opacity(0.).child(LABEL))
                .child(
                    face()
                        .opacity(1. - mix)
                        .text_size(Typography::TEXT_SM * (1. - mix * 0.5))
                        .child(LABEL),
                )
                .child(
                    face()
                        .opacity(mix)
                        .child(Icon::new(icon).size(px(8. + 8. * mix)).text_color(color)),
                ),
        )
        .on_click(move |_, _, cx| {
            let copied = copy_text(&path, cx);
            state.update(cx, |s, cx| {
                if s.success != Some(copied) || s.expiry.is_none() {
                    s.changed = motion_now(cx);
                }
                s.success = Some(copied);
                s.expiry = copied.then(|| {
                    cx.spawn(async move |state, cx| {
                        cx.background_executor().timer(COPY_HOLD).await;
                        let _ = state.update(cx, |s, cx| {
                            s.changed = motion_now(cx);
                            s.expiry = None;
                            cx.notify();
                        });
                    })
                });
                cx.notify();
            });
        })
}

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
    pub fn editor_sessions(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
                let mut actions =
                    div().flex().flex_wrap().gap_1().child(
                        copy_button(&e.id, &e.local_path, window, cx).disabled(self.queue_busy),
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
