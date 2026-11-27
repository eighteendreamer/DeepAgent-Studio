use gpui_kit::{assets::IconName, prelude::*, *};
pub struct AutomationPage;
impl Render for AutomationPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::page("automation-page", "自动化", "按计划或按需运行聊天。", cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(crate::ui::unavailable(
                        "automation-templates",
                        "查看模板",
                        IconName::LayoutGrid,
                    ))
                    .child(crate::ui::unavailable(
                        "automation-new",
                        "新建自动化",
                        IconName::Plus,
                    )),
            )
            .child(crate::ui::pending(
                IconName::Clock,
                "自动化任务尚未接入，请使用原桌面端。",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(crate::ui::unavailable(
                        "automation-daily",
                        "每日简报",
                        IconName::Clock,
                    ))
                    .child(crate::ui::unavailable(
                        "automation-weekly",
                        "每周回顾",
                        IconName::Clock,
                    ))
                    .child(crate::ui::unavailable(
                        "automation-monitor",
                        "项目监控",
                        IconName::ChartColumnIncreasing,
                    )),
            )
    }
}
