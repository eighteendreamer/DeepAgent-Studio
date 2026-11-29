use crate::backend::{self, plugins};
use deepagent_app_core::PluginSummaryDto;
use gpui_kit::{
    component::{
        input::{InputEvent, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

pub struct ExtensionsPage {
    pub(super) search: Entity<InputState>,
    pub(super) origin: &'static str,
    pub(super) items: Vec<PluginSummaryDto>,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) busy: HashSet<String>,
    pub(super) selected: Option<Entity<super::detail::Detail>>,
    pub(super) width: f32,
    pub(super) scroll: ScrollHandle,
    revision: Option<Arc<AtomicU64>>,
    observed: u64,
    observer: Option<Task<()>>,
}
impl ExtensionsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("搜索插件、能力或来源"));
        cx.subscribe(&search, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut page = Self {
            search,
            origin: "all",
            items: Vec::new(),
            loading: false,
            error: None,
            busy: HashSet::new(),
            selected: None,
            width: 1000.,
            scroll: ScrollHandle::new(),
            revision: None,
            observed: 0,
            observer: None,
        };
        page.load(w, cx);
        // Poll an atomic notification only. Filesystem observation and runtime
        // preparation stay in the one shared AppCore observer.
        page.observer = Some(cx.spawn_in(w, async move |page, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(750))
                .await;
            if page
                .update_in(cx, |p, w, cx| {
                    if p.revision
                        .as_ref()
                        .is_some_and(|r| r.load(Ordering::Acquire) != p.observed)
                        && !p.loading
                        && p.busy.is_empty()
                    {
                        p.load(w, cx);
                    }
                })
                .is_err()
            {
                break;
            }
        }));
        page
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        backend::run(
            w,
            cx,
            |s| {
                let revision = s.ext.plugin_revision.clone();
                let observed = revision.load(Ordering::Acquire);
                Ok((plugins::list(s)?, revision, observed))
            },
            |p, result, w, cx| {
                p.loading = false;
                match result {
                    Ok((items, revision, observed)) => {
                        p.items = items;
                        p.revision = Some(revision);
                        p.observed = observed;
                        p.error = None;
                        if let Some(detail) = &p.selected {
                            detail.update(cx, |d, cx| d.load(w, cx));
                        }
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    pub(super) fn select(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        self.selected = Some(cx.new(|cx| super::detail::Detail::new(id, page, w, cx)));
        cx.notify();
    }
    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        cx.notify();
    }
}
impl Render for ExtensionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(detail) = &self.selected {
            return div()
                .id("plugins-page")
                .size_full()
                .child(detail.clone())
                .into_any_element();
        }
        let page = cx.entity().downgrade();
        let probe = canvas(
            move |bounds, _, cx| {
                let _ = page.update(cx, |p, cx| {
                    let width = f32::from(bounds.size.width);
                    if (p.width - width).abs() > 1. {
                        p.width = width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        div()
            .id("plugins-page")
            .test_support()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(probe)
            .child(self.list(cx))
            .into_any_element()
    }
}
