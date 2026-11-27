use gpui_kit::{assets::IconName, prelude::*, *};
pub struct CanvasPage;
impl Render for CanvasPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::page("canvas-page", "无限画布", "工作画布", cx).child(crate::ui::pending(
            IconName::Shapes,
            "画布显示与交互尚未迁移，请使用原桌面端。",
            cx,
        ))
    }
}
