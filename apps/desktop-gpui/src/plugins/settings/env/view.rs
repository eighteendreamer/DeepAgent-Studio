use super::super::{controls as ui, copy};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{InputState, TextareaState},
    },
    prelude::*,
    *,
};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Route {
    List,
    Detail,
    Edit,
}
pub struct EnvironmentPage {
    pub(super) route: Route,
    pub(super) name: Entity<InputState>,
    pub(super) scripts: [[Entity<TextareaState>; 4]; 2],
    pub(super) platform: [usize; 2],
}
impl EnvironmentPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            route: Route::List,
            name: cx.new(|cx| InputState::new(w, cx).default_value("CodeSprout_Ai")),
            scripts: std::array::from_fn(|kind| {
                std::array::from_fn(|platform| {
                    cx.new(|cx|TextareaState::new(w,cx).default_value(if platform!=0{""}else if kind==0{"cd \"$CODEX_WORKTREE_PATH\"\npip install -r requirements.txt\nnpm install\n./run/setup.sh"}else{"docker compose down --remove-orphans\nrm -rf .cache/tmp"}))
                })
            }),
            platform: [0; 2],
        }
    }
    pub(super) fn navigate(&mut self, route: Route, cx: &mut Context<Self>) {
        self.route = route;
        cx.notify();
    }
    fn breadcrumb(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("env-back")
                    .ghost()
                    .label(copy::text("settings.env.back"))
                    .on_click(cx.listener(|p, _, _, cx| p.navigate(Route::List, cx))),
            )
            .child("/ 环境 / ")
            .child(
                Button::new("env-detail-link")
                    .ghost()
                    .label("CodeSprout_Ai")
                    .on_click(cx.listener(|p, _, _, cx| p.navigate(Route::Detail, cx))),
            )
            .when(self.route == Route::Edit, |d| d.child("/ 编辑"))
    }
}
impl Render for EnvironmentPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = ui::body();
        if self.route != Route::List {
            body = body.child(self.breadcrumb(cx));
        }
        body = body.child(match self.route {
            Route::List => self.list(cx),
            Route::Detail => self.detail(cx),
            Route::Edit => self.editor(cx),
        });
        ui::page("env-page", copy::text("settings.env.title"), cx).child(body)
    }
}
