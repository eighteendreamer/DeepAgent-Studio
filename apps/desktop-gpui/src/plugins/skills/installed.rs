use super::view::SkillsPage;
use deepagent_app_core::SkillDto;
use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};
pub(super) fn origin(value: &str) -> &str {
    match value {
        "built_in" => "内置",
        "installed" => "已安装",
        "user" => "用户",
        "workspace" => "工作区",
        x => x,
    }
}
pub(super) fn visual(skill: &SkillDto) -> impl IntoElement {
    let (icon, bg, fg) = match skill.id.as_str() {
        "agent-browser" => (IconName::Globe, 0xf3f4f6, 0x4b5563),
        "code-review-skill" => (IconName::Code, 0xf3e8ff, 0x9333ea),
        "mcp-builder" => (IconName::Server, 0xe0e7ff, 0x4f46e5),
        "planning-with-files" => (IconName::PenLine, 0xdbeafe, 0x2563eb),
        "rust-backend-review" => (IconName::GitBranch, 0xffedd5, 0xea580c),
        "ui-ux-pro-max" | "ui-ux-pro-max-skill" => (IconName::Layers, 0xdcfce7, 0x16a34a),
        "webapp-testing" => (IconName::Terminal, 0xfef9c3, 0xa16207),
        _ => (IconName::Box, 0xf3f4f6, 0x4b5563),
    };
    div()
        .size(px(40.))
        .flex_none()
        .rounded_lg()
        .bg(rgb(bg))
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(icon).size(px(20.)).text_color(rgb(fg)))
}
impl SkillsPage {
    pub(super) fn filtered(&self, cx: &App) -> Vec<SkillDto> {
        let q = self.search.read(cx).value().trim().to_lowercase();
        self.items
            .iter()
            .filter(|s| {
                q.is_empty()
                    || format!("{} {} {}", s.name, s.description, s.triggers.join(" "))
                        .to_lowercase()
                        .contains(&q)
            })
            .cloned()
            .collect()
    }
    pub(super) fn installed_list(&self, cx: &mut Context<Self>) -> Div {
        let items = self.filtered(cx);
        let mut list = div()
            .w_full()
            .max_w(px(1024.))
            .mx_auto()
            .child(
                div()
                    .text_size(px(16.))
                    .font_medium()
                    .child(format!("已发现 {} 个技能", items.len())),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .mt_1()
                    .mb_4()
                    .child("点击查看技能正文（Level 2 披露）；触发短语用于被动激活。"),
            );
        if items.is_empty() {
            return list.child(
                div()
                    .py_10()
                    .text_center()
                    .text_size(px(14.))
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.busy {
                        "正在加载技能…"
                    } else {
                        "没有匹配的技能"
                    }),
            );
        }
        for row in items.chunks(if self.width < 720. { 1 } else { 2 }) {
            let mut cells = div().flex().items_start().gap_6().mb_2();
            for skill in row {
                let selected =
                    self.drawer_open && self.selected.as_ref().is_some_and(|s| s.id == skill.id);
                let select = skill.clone();
                let remove = skill.clone();
                let mut cell = div()
                    .id(SharedString::from(format!("skill-tile-{}", skill.id)))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .rounded_xl()
                    .group("skill-row")
                    .when(selected, |d| d.bg(cx.theme().foreground.opacity(0.08)))
                    .hover(|s| s.bg(cx.theme().muted))
                    .child(
                        Button::new(SharedString::from(format!("skill-open-{}", skill.id)))
                            .ghost()
                            .accessibility_label(skill.name.clone())
                            .h_auto()
                            .flex_1()
                            .min_w_0()
                            .p_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_4()
                                    .min_w_0()
                                    .w_full()
                                    .child(visual(skill))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_size(px(14.))
                                                            .line_height(px(20.))
                                                            .font_medium()
                                                            .truncate()
                                                            .child(skill.name.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .border_1()
                                                            .border_color(cx.theme().border)
                                                            .rounded_full()
                                                            .px_1()
                                                            .text_size(px(10.))
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(
                                                                origin(&skill.origin).to_string(),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .mt(px(2.))
                                                    .text_size(px(12.))
                                                    .line_height(px(18.))
                                                    .text_color(cx.theme().muted_foreground)
                                                    .truncate()
                                                    .child(skill.description.clone()),
                                            ),
                                    ),
                            )
                            .on_click(
                                cx.listener(move |p, _, w, cx| p.select(select.clone(), w, cx)),
                            ),
                    );
                if skill.origin != "built_in" {
                    cell = cell.child(
                        Button::new(SharedString::from(format!("skill-remove-{}", skill.id)))
                            .ghost()
                            .icon(IconName::Trash)
                            .accessibility_label("卸载技能")
                            .mr_2()
                            .opacity(0.)
                            .group_hover("skill-row", |s| s.opacity(1.))
                            .focus(|s| s.opacity(1.))
                            .on_click(
                                cx.listener(move |p, _, w, cx| p.uninstall(remove.clone(), w, cx)),
                            ),
                    );
                }
                cells = cells.child(cell);
            }
            if self.width >= 720. && row.len() == 1 {
                cells = cells.child(div().flex_1().min_w_0());
            }
            list = list.child(cells);
        }
        list
    }
}
