//! Row-scoped Arc menu; all actions retain the existing file-operation boundary.
use super::{panel::FilePanel, PanelAction, Requested};
use crate::backend::files::FileEndpoint;
use arc_gpui::ui::{ContextMenu, ContextMenuItem};
use gpui_kit::prelude::*;

#[derive(Clone, Copy)]
enum Action {
    Copy(bool),
    Operation(PanelAction),
}
impl FilePanel {
    pub(super) fn context_menu(
        &self,
        index: usize,
        child: impl IntoElement,
        cx: &Context<Self>,
    ) -> ContextMenu {
        let listing = self.listing.as_ref().expect("rendered file listing");
        let entry = &listing.files.entries[index];
        let disabled = self.busy || self.error.is_some();
        let single = !self.selected.contains(&entry.path) || self.selected.len() == 1;
        let remote = self.endpoint != FileEndpoint::Local;
        let ordinary = !entry.is_dir && !entry.is_symlink;
        let items = [
            ("copy-name", "复制名称", Action::Copy(false), disabled),
            ("copy-path", "复制路径", Action::Copy(true), disabled),
            (
                "properties",
                "属性",
                Action::Operation(PanelAction::Properties),
                disabled || !single || !remote,
            ),
            (
                "extract",
                "解压",
                Action::Operation(PanelAction::Extract),
                disabled || !single || !remote || !ordinary,
            ),
            (
                "editor",
                "外部编辑",
                Action::Operation(PanelAction::Editor),
                disabled || !single || !remote || !ordinary,
            ),
        ]
        .into_iter()
        .map(|(id, label, action, disabled)| {
            let owner = cx.entity().downgrade();
            let revision = self.menu_revision();
            let path = entry.path.clone();
            ContextMenuItem::new(id, label)
                .disabled(disabled)
                .on_select(move |_, w, cx| {
                    let _ = owner.update(cx, |p, cx| {
                        // A retained/deferred menu must never operate on a new directory.
                        if p.menu_revision() != revision || p.busy || p.error.is_some() {
                            return;
                        }
                        let Some(index) = p
                            .listing
                            .as_ref()
                            .and_then(|l| l.files.entries.iter().position(|e| e.path == path))
                        else {
                            return;
                        };
                        p.context_select(index, cx);
                        p.list_focus.focus(w, cx);
                        match action {
                            Action::Copy(path) => p.copy(path, w, cx),
                            Action::Operation(action) => cx.emit(Requested(action)),
                        }
                    });
                })
        });
        ContextMenu::new(self.menu_id(index))
            .label(format!("{}的文件菜单", entry.name))
            .items(items.filter(|_| self.context_row == Some(index)))
            .child(child)
    }
    pub(super) fn menu_id(&self, index: usize) -> String {
        format!("{}-file-menu-{}-{index}", self.side, self.menu_revision())
    }
}
