//! Native presentation of the existing AppCore approval request and resolution.
use deepagent_app_core::{dto::ApprovalRequestDto, ChatService};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        WindowExt,
    },
    prelude::*,
    *,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub struct Approval {
    pub request: ApprovalRequestDto,
    chat: Arc<ChatService>,
    resolved: AtomicBool,
}
impl Approval {
    pub fn new(request: ApprovalRequestDto, chat: Arc<ChatService>) -> Self {
        Self {
            request,
            chat,
            resolved: AtomicBool::new(false),
        }
    }
    fn resolve(&self, approved: bool) -> super::Result<()> {
        if self.resolved.load(Ordering::Acquire) {
            return Ok(());
        }
        self.chat
            .resolve_approval_scoped(
                &self.request.call_id,
                approved,
                Some("single_call"),
                "native_settings_user",
            )
            .map_err(|e| e.to_string())?;
        self.resolved.store(true, Ordering::Release);
        Ok(())
    }
    pub fn show(self, window: &mut Window, cx: &mut App) {
        let approval = Arc::new(self);
        window.open_dialog(cx, move |dialog, _, cx| {
            let allow = approval.clone();
            let deny = approval.clone();
            let close = approval.clone();
            crate::theme::dialog(dialog, cx)
                .title("工具调用审批")
                .child(format!(
                    "{} · {}",
                    approval.request.tool, approval.request.risk
                ))
                .child(approval.request.reason.clone())
                .child(
                    div()
                        .max_h(px(260.))
                        .id("native-approval-args")
                        .overflow_y_scroll()
                        .child(approval.request.arguments.clone()),
                )
                .on_close(move |_, w, cx| {
                    if let Err(e) = close.resolve(false) {
                        crate::feedback::error(e, w, cx);
                    }
                })
                .footer(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("native-approval-deny")
                                .outline()
                                .label("拒绝")
                                .on_click(move |_, w, cx| match deny.resolve(false) {
                                    Ok(()) => w.close_dialog(cx),
                                    Err(e) => crate::feedback::error(e, w, cx),
                                }),
                        )
                        .child(
                            Button::new("native-approval-allow")
                                .primary()
                                .label("仅允许本次")
                                .on_click(move |_, w, cx| match allow.resolve(true) {
                                    Ok(()) => w.close_dialog(cx),
                                    Err(e) => crate::feedback::error(e, w, cx),
                                }),
                        ),
                )
        });
    }
}
impl Drop for Approval {
    fn drop(&mut self) {
        // Window/page loss must never leave a tool approved or awaiting a ghost UI.
        let _ = self.resolve(false);
    }
}
