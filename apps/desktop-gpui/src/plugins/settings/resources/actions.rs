//! Same row action slot across download, installation and installed states.
use super::view::{ResourcesPage, Transfer};
use crate::backend::resources::Resource;
use gpui_kit::{
    assets::IconName,
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};

impl Transfer {
    pub(super) fn label(&self) -> String {
        if self.cancelling || self.requested && !self.committing {
            "取消中…".into()
        } else if self.committing {
            "安装中…".into()
        } else {
            self.total
                .filter(|t| *t > 0)
                .map(|total| {
                    format!(
                        "{:.0}%",
                        (self.downloaded as f64 / total as f64 * 100.).min(100.)
                    )
                })
                .unwrap_or_else(|| "…".into())
        }
    }
}

impl ResourcesPage {
    pub(super) fn actions(&self, r: &Resource, cx: &mut Context<Self>) -> Div {
        let mut actions = div().ml_auto().flex_none().flex().items_center().gap_2();
        let id = r.id.clone();
        if let Some(t) = self.transfers.get(&r.id) {
            return actions.child(
                Button::new(format!("resource-cancel-{}", r.id))
                    .outline()
                    .border_color(cx.theme().border)
                    .h(px(32.))
                    .min_w(px(48.))
                    .label(t.label())
                    .tooltip("取消下载")
                    .accessibility_label(format!("取消下载 {}，{}", r.name, t.label()))
                    .disabled(t.cancelling || t.committing || t.requested)
                    .on_click(cx.listener(move |p, _, w, cx| p.cancel(id.clone(), w, cx))),
            );
        }
        if !r.installed {
            return actions.child(
                Button::new(format!("resource-install-{}", r.id))
                    .outline()
                    .border_color(cx.theme().border)
                    .h(px(32.))
                    .label(if !r.available_for_platform {
                        "不可用"
                    } else if self.failed.contains(&r.id) {
                        "重试"
                    } else {
                        "下载"
                    })
                    .when(!r.available_for_platform, |b| b.tooltip("当前系统不可用"))
                    .disabled(self.busy || !r.available_for_platform)
                    .on_click(cx.listener(move |p, _, w, cx| p.install(id.clone(), w, cx))),
            );
        }
        if let Some(path) = &r.install_path {
            let path = std::path::PathBuf::from(path);
            actions = actions.child(
                Button::new(format!("resource-reveal-{}", r.id))
                    .ghost()
                    .h(px(32.))
                    .icon(IconName::Folder)
                    .label("定位文件")
                    // RuntimeStatus.install_path is the install directory, not an executable.
                    .on_click(move |_, _, cx| cx.open_with_system(&path)),
            );
        }
        if !matches!(r.install_source.as_deref(), Some("fallback" | "system")) {
            let page = cx.entity().downgrade();
            let resource = r.clone();
            actions = actions.child(
                Button::new(format!("resource-more-{}", r.id))
                    .ghost()
                    .h(px(32.))
                    .w(px(32.))
                    .icon(IconName::Ellipsis)
                    .accessibility_label(format!("{} 的更多操作", r.name))
                    .disabled(self.busy || !self.transfers.is_empty())
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let page = page.clone();
                        let resource = resource.clone();
                        menu.item(PopupMenuItem::new("卸载…").icon(IconName::Trash).on_click(
                            move |_, w, cx| {
                                let _ = page.update(cx, |_, cx| {
                                    Self::confirm_uninstall(resource.clone(), w, cx)
                                });
                            },
                        ))
                    }),
            );
        }
        actions
    }
    fn confirm_uninstall(r: Resource, w: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        w.open_dialog(cx, move |dialog, _, cx| {
            let page = page.clone();
            let id = r.id.clone();
            crate::theme::dialog(dialog, cx)
                .centered()
                .title(format!("卸载 {}？", r.name))
                .child("相关功能下次使用前需要重新下载此资源。")
                .footer(crate::plugins::settings::controls::confirmation_footer())
                .on_ok(move |_, w, cx| {
                    let _ = page.update(cx, |p, cx| p.uninstall(id.clone(), w, cx));
                    true
                })
        });
    }
}
