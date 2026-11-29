use crate::backend::{self, knowledge};
use deepagent_app_core::KnowledgeDto;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

pub struct KnowledgePage {
    pub(super) search: Entity<InputState>,
    pub(super) data: Option<knowledge::Snapshot>,
    pub(super) loading: bool,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) selected: Option<KnowledgeDto>,
    pub(super) editor: Option<Entity<super::editor::Editor>>,
    pub(super) drawer_open: bool,
    pub(super) width: f32,
    pub(super) dialog_open: bool,
    pub(super) detail_focus: FocusHandle,
    pub(super) body_bounds: Option<Bounds<Pixels>>,
    pub(super) settings_open: bool,
}
impl KnowledgePage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("搜索标题、正文或标签"));
        cx.subscribe(&search, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut p = Self {
            search,
            data: None,
            loading: false,
            busy: false,
            error: None,
            selected: None,
            editor: None,
            drawer_open: false,
            width: 1200.,
            dialog_open: false,
            detail_focus: cx.focus_handle(),
            body_bounds: None,
            settings_open: false,
        };
        p.load(false, w, cx);
        p
    }
    pub(super) fn load(&mut self, rescan: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading || self.busy {
            return;
        }
        self.loading = true;
        backend::run(
            w,
            cx,
            move |s| knowledge::load(s, rescan),
            |p, r, _, _| {
                p.loading = false;
                match r {
                    Ok(data) => {
                        if let Some(entry) = &p.selected {
                            p.selected = data.entries.iter().find(|e| e.id == entry.id).cloned();
                            if p.selected.is_none() && p.editor.is_none() {
                                p.drawer_open = false;
                            }
                        }
                        p.data = Some(data);
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    pub(super) fn filtered(&self, cx: &App) -> Vec<&KnowledgeDto> {
        let q = self.search.read(cx).value().trim().to_lowercase();
        self.data
            .as_ref()
            .map(|d| {
                d.entries
                    .iter()
                    .filter(|e| super::model::matches(e, &q))
                    .collect()
            })
            .unwrap_or_default()
    }
    pub(super) fn select(&mut self, entry: KnowledgeDto, cx: &mut Context<Self>) {
        if self.drawer_open && self.editor.is_some() || self.busy {
            return;
        }
        self.editor = None;
        self.selected = Some(entry);
        self.drawer_open = true;
        cx.notify();
    }
    pub(super) fn edit(
        &mut self,
        entry: Option<KnowledgeDto>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.loading || self.data.is_none() {
            return;
        }
        self.selected = entry.clone();
        let owner = cx.entity().downgrade();
        self.editor = Some(cx.new(|cx| super::editor::Editor::new(owner, entry, w, cx)));
        self.drawer_open = true;
        cx.notify();
    }
    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.dialog_open || self.settings_open {
            return;
        }
        self.drawer_open = false;
        cx.notify();
    }
    pub(super) fn cancel_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.selected.is_some() {
            self.editor = None;
            self.detail_focus.focus(w, cx);
        } else {
            self.drawer_open = false;
        }
        cx.notify();
    }
    pub(super) fn mode(&mut self, graph: bool, cx: &mut Context<Self>) {
        if graph || self.busy || (self.drawer_open && self.editor.is_some()) {
            return;
        }
        self.drawer_open = false;
        self.selected = None;
        self.editor = None;
        cx.notify();
    }
}
