use super::view::ShortcutsPage;
use crate::{backend, features::shortcuts::Bindings};
use gpui_kit::*;

impl ShortcutsPage {
    pub(super) fn save_binding(
        &mut self,
        id: &str,
        slot: usize,
        key: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let mut bindings = cx.global::<Bindings>().clone();
        if let Err(error) = bindings.assign(id, slot, key) {
            crate::feedback::error(error, w, cx);
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |services| {
                services.save_ui_preferences("shortcuts", &bindings)?;
                Ok(bindings)
            },
            |page, result, w, cx| {
                page.busy = false;
                match result {
                    Ok(bindings) => {
                        cx.set_global(bindings);
                        cx.refresh_windows();
                    }
                    Err(error) => crate::feedback::error(error, w, cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}
