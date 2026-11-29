use super::{model, view::KnowledgePage};
use crate::{
    backend::{self, knowledge},
    theme,
};
use deepagent_app_core::{KnowledgeDraftDto, KnowledgeDto};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, App, AppContext, Bounds, ElementId, Entity, SharedString, TestAppContext,
    WindowBounds, WindowOptions,
};
use std::{fs, time::Duration};

async fn open(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, Entity<KnowledgePage>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(850.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| KnowledgePage::new(w, cx))
            },
        )
        .unwrap()
    });
    loaded(cx, pair.0, &pair.1).await;
    pair
}
async fn loaded(cx: &mut TestAppContext, h: AnyWindowHandle, page: &Entity<KnowledgePage>) {
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).loading && !p.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| w.render_frame(cx)).unwrap();
}
fn draft(title: &str, scope: &str) -> KnowledgeDraftDto {
    KnowledgeDraftDto {
        title: title.into(),
        body: format!("正文 {title} <literal>\n第二行"),
        kind: Some("note".into()),
        tags: vec![format!("tag-{title}")],
        scope: Some(scope.into()),
        source_session: None,
        tier: None,
        importance: None,
    }
}
fn seed(cx: &mut App) -> Vec<KnowledgeDto> {
    let s = backend::test_services(cx);
    ["Alpha", "Beta", "Gamma", "Delta"]
        .iter()
        .map(|title| knowledge::save(&s.knowledge, draft(title, "global")).unwrap())
        .collect()
}
fn card(e: &KnowledgeDto) -> SharedString {
    format!("knowledge-entry-{}", e.id).into()
}

#[gpui_kit::test]
async fn list_is_default_responsive_and_searches_title_body_tags(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    let entries = cx
        .update_window(h, |_, w, cx| {
            let entries = seed(cx);
            page.update(cx, |p, cx| p.load(false, w, cx));
            entries
        })
        .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("knowledge-content").label(), Some("列表"));
        assert_eq!(w.find("knowledge-graph").disabled(), Some(true));
        let sorted = page.read(cx).filtered(cx);
        let a = w.find(card(sorted[0])).bounds();
        let b = w.find(card(sorted[1])).bounds();
        let c = w.find(card(sorted[2])).bounds();
        assert_eq!(a.top(), b.top());
        assert_eq!(a.top(), c.top());
        assert!(a.size.width > px(300.));
        assert!(b.left() > a.right());
        w.click("knowledge-search", cx);
        w.input("tag-BETA", cx);
        w.render_frame(cx);
        assert_eq!(page.read(cx).filtered(cx).len(), 1);
        assert!(w.find(card(&entries[1])).visible());
        assert!(w.try_find(card(&entries[0])).is_none());
        w.press("ctrl-a", cx);
        w.input("第二行", cx);
        w.render_frame(cx);
        assert_eq!(page.read(cx).filtered(cx).len(), 4);
        w.press("ctrl-a", cx);
        w.input("no-match", cx);
        w.render_frame(cx);
        assert!(w.find("knowledge-empty-action").visible());
        w.click("knowledge-empty-action", cx);
        w.render_frame(cx);
        assert_eq!(page.read(cx).filtered(cx).len(), 4);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn new_entry_drawer_saves_real_vault_and_edit_cancel_returns_detail(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1200.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("knowledge-new", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("knowledge-detail").is_some_and(|e| e.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("knowledge-detail").visible());
        assert!((f32::from(w.find("knowledge-detail").bounds().size.width) - 480.).abs() < 1.);
        assert_eq!(w.find("knowledge-editor-save").disabled(), Some(true));
        w.click("knowledge-field-title", cx);
        w.input("原生知识", cx);
        w.click("knowledge-field-tags", cx);
        w.input("rust, gpui, , 中文", cx);
        w.click("knowledge-field-body", cx);
        w.input("# 原样正文\n<unsafe> 不应解释成 HTML", cx);
        w.render_frame(cx);
        w.click("knowledge-editor-save", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(page.read(cx).editor.is_none());
        let saved = page.read(cx).selected.clone().unwrap();
        assert_eq!(saved.tags, ["rust", "gpui", "中文"]);
        let s = backend::test_services(cx);
        assert_eq!(s.knowledge.get(&saved.id), Some(saved.clone()));
        let reopened =
            deepagent_app_core::KnowledgeService::open(s.db.data_root(), s.db.data_root()).unwrap();
        assert_eq!(reopened.get(&saved.id), Some(saved));
        w.clear_notifications(cx);
        w.click("knowledge-edit", cx);
        w.render_frame(cx);
        w.click("knowledge-field-title", cx);
        w.press("ctrl-a", cx);
        w.input("取消后的标题", cx);
        w.click("knowledge-editor-cancel", cx);
        w.render_frame(cx);
        assert!(w.find("knowledge-edit").visible());
        assert!(page.read(cx).editor.is_none());
        assert_eq!(s.knowledge.list().len(), 1);
        assert_eq!(page.read(cx).selected.as_ref().unwrap().title, "原生知识");
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!page.read(cx).drawer_open);
        w.click("knowledge-new", cx);
        w.render_frame(cx);
        assert_eq!(
            page.read(cx)
                .editor
                .as_ref()
                .unwrap()
                .read(cx)
                .title
                .read(cx)
                .value(),
            ""
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn selectors_and_narrow_drawer_keep_editor_open(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 560.).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("knowledge-new", cx);
        w.render_frame(cx);
        assert_eq!(w.find("knowledge-detail").bounds().size.width, px(560.));
        w.click("knowledge-field-kind", cx);
        w.render_frame(cx);
        w.click(
            ElementId::NamedChild(
                ElementId::from("knowledge-field-kind").into(),
                "option-command".into(),
            ),
            cx,
        );
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        w.click("knowledge-field-scope", cx);
        w.render_frame(cx);
        w.click(
            ElementId::NamedChild(
                ElementId::from("knowledge-field-scope").into(),
                "option-project".into(),
            ),
            cx,
        );
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        w.click("knowledge-field-title", cx);
        w.input("project-command", cx);
        w.click("knowledge-field-body", cx);
        w.input("cargo check", cx);
        w.click("knowledge-editor-save", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, _, cx| {
        let selected = page.read(cx).selected.as_ref().unwrap();
        assert_eq!(selected.kind, "command");
        assert_eq!(selected.scope, "project");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn delete_is_confirmed_and_drafts_promote_or_discard_real_files(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1200.).await;
    let e = cx
        .update_window(h, |_, w, cx| {
            let entries = seed(cx);
            page.update(cx, |p, cx| p.load(false, w, cx));
            entries[0].clone()
        })
        .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.click(card(&e), cx);
        w.render_frame(cx);
        w.click("knowledge-delete", cx);
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        assert!(w.find("knowledge-delete-dialog").visible());
        w.click("knowledge-delete-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::test_services(cx).knowledge.get(&e.id).is_some());
        w.click("knowledge-delete", cx);
        w.render_frame(cx);
        w.click("knowledge-delete-confirm", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::test_services(cx).knowledge.get(&e.id).is_none());
        let s = backend::test_services(cx);
        let root = s.db.data_root().join("knowledge/.drafts");
        fs::create_dir_all(&root).unwrap();
        for name in ["accept-me", "discard-me"] {
            fs::write(
                root.join(format!("{name}.md")),
                format!("---\ntitle: {name}\nkind: note\nstatus: draft\n---\nPending body {name}"),
            )
            .unwrap();
        }
        page.update(cx, |p, cx| p.load(true, w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(page.read(cx).data.as_ref().unwrap().drafts.len(), 2);
        w.click("knowledge-drafts", cx);
        w.render_frame(cx);
        w.click(("knowledge-draft-accept", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        page.read(cx).data.as_ref().unwrap().drafts.len() == 1
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click(("knowledge-draft-discard", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        page.read(cx).data.as_ref().unwrap().drafts.is_empty()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("knowledge-drafts-dialog").visible());
        assert_eq!(backend::test_services(cx).knowledge.list().len(), 4);
        w.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn settings_switches_update_shared_runtime_and_refresh_retains_search(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1000.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(false, w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.click("knowledge-search", cx);
        w.input("Alpha", cx);
        w.click("knowledge-settings", cx);
        w.render_frame(cx);
        assert!(w.find("knowledge-settings-content").visible());
        w.click("knowledge-passive", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(!backend::test_services(cx).knowledge.passive_enabled());
        w.click("knowledge-capture", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(!backend::test_services(cx).knowledge.auto_capture_enabled());
        w.press("escape", cx);
        w.click("knowledge-refresh", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, _, cx| {
        assert_eq!(page.read(cx).filtered(cx).len(), 1);
    })
    .unwrap();
}

#[gpui_kit::test]
fn project_bound_editor_and_global_visibility_share_one_service(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let s = backend::test_services(cx);
        let a = s.db.data_root().join("project-a");
        let b = s.db.data_root().join("project-b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        s.ext.projects.add_project(a.to_str().unwrap()).unwrap();
        s.ext.projects.set_active(a.to_str().unwrap()).unwrap();
        let first = knowledge::load(&s, false).unwrap();
        s.ext.projects.add_project(b.to_str().unwrap()).unwrap();
        s.ext.projects.set_active(b.to_str().unwrap()).unwrap();
        let second = knowledge::load(&s, false).unwrap();
        let saved = knowledge::save(&first.service, draft("Only A", "project")).unwrap();
        assert!(first.service.get(&saved.id).is_some());
        assert!(second.service.get(&saved.id).is_none());
        let global = knowledge::save(&first.service, draft("Shared", "global")).unwrap();
        assert!(second.service.get(&global.id).is_some());
        let mut invalid = draft("", "global");
        invalid.body.clear();
        assert!(knowledge::save(&first.service, invalid).is_err());
        assert_eq!(first.service.list().len(), 2);
    });
}

#[gpui_kit::test]
async fn toolbar_overlays_preserve_unsaved_editor_and_escape_restores_drawer(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1200.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("knowledge-new", cx);
        w.render_frame(cx);
        w.click("knowledge-field-title", cx);
        w.input("未保存的草稿", cx);
        w.click("knowledge-drafts", cx);
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        assert!(w.find("knowledge-drafts-dialog").visible());
        w.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(page.read(cx).drawer_open);
        w.click("knowledge-settings", cx);
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        assert!(page.read(cx).settings_open);
        w.click("knowledge-passive", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(page.read(cx).drawer_open);
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(page.read(cx).drawer_open);
        assert!(!page.read(cx).settings_open);
        assert_eq!(
            page.read(cx)
                .editor
                .as_ref()
                .unwrap()
                .read(cx)
                .title
                .read(cx)
                .value(),
            "未保存的草稿"
        );
        w.click("knowledge-detail-close", cx);
        assert!(!page.read(cx).drawer_open);
    })
    .unwrap();
}
#[test]
fn responsive_columns_and_original_tag_parsing() {
    assert_eq!(model::columns(1300.), 3);
    assert_eq!(model::columns(800.), 2);
    assert_eq!(model::columns(560.), 1);
    assert_eq!(model::tags(" rust, ,中文,gpui "), ["rust", "中文", "gpui"]);
}
