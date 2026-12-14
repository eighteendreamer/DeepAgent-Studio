use super::view::{EnvironmentPage, Route};
use crate::{backend, theme};
use deepagent_app_core::project_service::ProjectEnvironment;
use gpui_kit::{
    point, px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, ElementId, Entity, TestAppContext, WindowBounds,
    WindowOptions,
};
use std::time::Duration;

async fn open(
    cx: &mut TestAppContext,
    width: f32,
) -> (AnyWindowHandle, Entity<EnvironmentPage>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        for name in ["Alpha", "Beta"] {
            let path = root.path().join(name);
            std::fs::create_dir(&path).unwrap();
            s.ext.projects.add_project(path.to_str().unwrap()).unwrap();
        }
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(1600.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| EnvironmentPage::new(w, cx))
            },
        )
        .unwrap()
    });
    ready(cx, pair.0, &pair.1).await;
    (pair.0, pair.1, root)
}
async fn ready(cx: &mut TestAppContext, h: AnyWindowHandle, p: &Entity<EnvironmentPage>) {
    let p = p.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| w.render_frame(cx)).unwrap();
}

#[gpui_kit::test]
async fn project_row_padding_plus_and_keyboard_share_one_accessible_target(
    cx: &mut TestAppContext,
) {
    let (h, p, _root) = open(cx, 1100.).await;
    cx.update_window(h, |_, w, cx| {
        let row = w.find(("env-project", 0usize));
        assert_eq!(row.bounds().size.width, px(700.));
        assert_eq!(row.bounds().size.height, px(52.));
        assert_eq!(row.role(), Some(gpui_kit::Role::Button));
        assert_eq!(row.label(), Some("查看 Alpha 的环境"));
        // Padding belongs to the row rather than an inert outer card.
        w.click_at(("env-project", 0usize), point(px(4.), px(26.)), cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).route, Route::Detail);
        assert_eq!(
            p.read(cx).selected.as_ref().unwrap().path,
            _root.path().join("Alpha").to_str().unwrap()
        );
        p.update(cx, |p, cx| p.navigate(Route::List, cx));
        w.render_frame(cx);
        assert_ne!(
            w.find(("env-project-add", 1usize)).role(),
            Some(gpui_kit::Role::Button)
        );
        w.click(("env-project-add", 1usize), cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    for key in ["enter", "space"] {
        cx.update_window(h, |_, w, cx| {
            assert_eq!(
                p.read(cx).selected.as_ref().unwrap().path,
                _root.path().join("Beta").to_str().unwrap()
            );
            p.update(cx, |p, cx| p.navigate(Route::List, cx));
            w.render_frame(cx);
            for _ in 0..5 {
                if w.find(("env-project", 1usize)).focused() == Some(true) {
                    break;
                }
                w.focus_next(cx);
                w.render_frame(cx);
            }
            assert_eq!(w.find(("env-project", 1usize)).focused(), Some(true));
            w.press(key, cx);
        })
        .unwrap();
        ready(cx, h, &p).await;
        cx.update(|cx| assert_eq!(p.read(cx).route, Route::Detail));
    }
}
fn crumb(i: usize) -> ElementId {
    ElementId::NamedChild(
        ElementId::from("env-breadcrumb").into(),
        format!("crumb-btn-{i}").into(),
    )
}
fn tab(kind: usize, value: &str) -> ElementId {
    ElementId::NamedChild(
        ElementId::from(("env-tabs", kind)).into(),
        format!("tab-{value}").into(),
    )
}
async fn edit(cx: &mut TestAppContext, h: AnyWindowHandle, p: &Entity<EnvironmentPage>, i: usize) {
    cx.update_window(h, |_, w, cx| w.click(("env-project", i), cx))
        .unwrap();
    ready(cx, h, p).await;
    cx.update_window(h, |_, w, cx| {
        reveal(w, "env-create", cx);
        w.click("env-create", cx);
        w.render_frame(cx);
    })
    .unwrap();
}
fn reveal(w: &mut gpui_kit::Window, id: impl Into<ElementId>, cx: &mut gpui_kit::App) {
    let bounds = w.find("env-page").bounds();
    let target = w.find(id).bounds();
    w.scroll(
        "env-page",
        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
            px(0.),
            bounds.center().y - target.center().y,
        )),
        cx,
    );
}
#[gpui_kit::test]
async fn real_projects_breadcrumb_create_save_and_reopen_are_bound_to_selected_path(
    cx: &mut TestAppContext,
) {
    let (h, p, _root) = open(cx, 1100.).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("env-content").bounds().size.width, px(700.));
        w.click("env-learn-more", cx);
        w.render_frame(cx);
        let center = w.within("dialog").find("surface").bounds().center();
        let viewport = w.viewport_size();
        assert!((center.x - viewport.width / 2.).abs() <= px(2.));
        assert!((center.y - viewport.height / 2.).abs() <= px(2.));
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(
            (w.find(("env-project-content", 0usize)).bounds().left()
                - w.find(("env-project", 0usize)).bounds().left()
                - px(12.))
            .abs()
                < px(2.)
        );
        assert!(w.find(("env-project", 1usize)).visible());
        assert!(w.try_find(("env-project", 2usize)).is_none());
        assert_ne!(w.find("env-add-project").disabled(), Some(true));
    })
    .unwrap();
    edit(cx, h, &p, 1).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            p.read(cx).selected.as_ref().unwrap().path,
            _root.path().join("Beta").to_str().unwrap()
        );
        assert_eq!(p.read(cx).name.read(cx).value(), "Beta");
        assert!(p.read(cx).scripts[0][0].read(cx).value().is_empty());
        w.click("env-name", cx);
        w.press("ctrl-a", cx);
        w.input("Beta 本地", cx);
        w.render_frame(cx);
        reveal(w, "env-save", cx);
        w.click("env-save", cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).route, Route::Detail);
        assert_ne!(p.read(cx).snapshot.revision, 0);
        assert_eq!(
            backend::test_services(cx)
                .ext
                .projects
                .environment(_root.path().join("Beta").to_str().unwrap())
                .unwrap()
                .value
                .unwrap()
                .name,
            "Beta 本地"
        );
        assert!(backend::test_services(cx)
            .ext
            .projects
            .environment(_root.path().join("Alpha").to_str().unwrap())
            .unwrap()
            .value
            .is_none());
        reveal(w, "env-create", cx);
        w.click("env-create", cx);
        w.render_frame(cx);
        assert_eq!(p.read(cx).name.read(cx).value(), "Beta 本地");
        assert_eq!(w.find("env-save").disabled(), Some(true));
        reveal(w, crumb(2), cx);
        w.click(crumb(2), cx);
        w.render_frame(cx);
        assert_eq!(p.read(cx).route, Route::Detail);
        reveal(w, crumb(0), cx);
        w.click(crumb(0), cx);
        w.render_frame(cx);
        assert!(w.find(("env-project", 0usize)).visible());
    })
    .unwrap();
}
#[gpui_kit::test]
async fn platform_script_tabs_and_custom_action_crud_roundtrip(cx: &mut TestAppContext) {
    let (h, p, _root) = open(cx, 1100.).await;
    edit(cx, h, &p, 0).await;
    cx.update_window(h, |_, w, cx| {
        for kind in 0usize..2 {
            for (index, platform) in ["default", "macOS", "Linux", "Windows"].iter().enumerate() {
                w.click(tab(kind, platform), cx);
                w.render_frame(cx);
                assert_eq!(p.read(cx).platform[kind], index);
                w.click(("env-script", kind), cx);
                w.input(&format!("echo {kind}-{platform}\necho second line"), cx);
            }
        }
        reveal(w, "env-add-action", cx);
        w.click("env-add-action", cx);
        w.render_frame(cx);
        reveal(w, "env-action-name-0", cx);
        w.click("env-action-name-0", cx);
        w.input("构建", cx);
        reveal(w, ("env-action-script", 0usize), cx);
        w.click(("env-action-script", 0usize), cx);
        w.input("echo build", cx);
        w.render_frame(cx);
        reveal(w, "env-save", cx);
        w.click("env-save", cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).route, Route::Detail);
        let saved = backend::test_services(cx)
            .ext
            .projects
            .environment(_root.path().join("Alpha").to_str().unwrap())
            .unwrap()
            .value
            .unwrap();
        assert_eq!(saved.setup.windows, "echo 0-Windows\necho second line");
        assert_eq!(saved.cleanup.linux, "echo 1-Linux\necho second line");
        assert_eq!(saved.actions[0].name, "构建");
        assert_eq!(saved.actions[0].script, "echo build");
        reveal(w, "env-create", cx);
        w.click("env-create", cx);
        w.render_frame(cx);
        assert_eq!(p.read(cx).actions[0].script.read(cx).value(), "echo build");
        reveal(w, "env-action-name-0", cx);
        w.click("env-action-name-0", cx);
        w.press("ctrl-a", cx);
        w.input("测试", cx);
        reveal(w, ("env-action-script", 0usize), cx);
        w.click(("env-action-script", 0usize), cx);
        w.press("ctrl-a", cx);
        w.input("echo test", cx);
        w.render_frame(cx);
        reveal(w, "env-save", cx);
        w.click("env-save", cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            p.read(cx).snapshot.value.as_ref().unwrap().actions[0].name,
            "测试"
        );
        reveal(w, "env-create", cx);
        w.click("env-create", cx);
        w.render_frame(cx);
        reveal(w, ("env-action-remove", 0usize), cx);
        w.click(("env-action-remove", 0usize), cx);
        w.render_frame(cx);
        reveal(w, "env-save", cx);
        w.click("env-save", cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, _, cx| {
        assert!(backend::test_services(cx)
            .ext
            .projects
            .environment(_root.path().join("Alpha").to_str().unwrap())
            .unwrap()
            .value
            .unwrap()
            .actions
            .is_empty())
    })
    .unwrap();
}
#[gpui_kit::test]
async fn failed_save_retains_draft_and_rejects_concurrent_overwrite(cx: &mut TestAppContext) {
    let (h, p, _root) = open(cx, 1100.).await;
    edit(cx, h, &p, 0).await;
    cx.update_window(h, |_, w, cx| {
        w.click("env-name", cx);
        w.press("ctrl-a", cx);
        w.input("我的草稿", cx);
        backend::test_services(cx)
            .ext
            .projects
            .save_environment(
                _root.path().join("Alpha").to_str().unwrap(),
                0,
                ProjectEnvironment {
                    name: "其他窗口".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        w.render_frame(cx);
        reveal(w, "env-save", cx);
        w.click("env-save", cx);
    })
    .unwrap();
    ready(cx, h, &p).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).route, Route::Edit);
        reveal(w, "env-error", cx);
        assert!(w.find("env-error").visible());
        assert_eq!(p.read(cx).name.read(cx).value(), "我的草稿");
        assert_eq!(
            backend::test_services(cx)
                .ext
                .projects
                .environment(_root.path().join("Alpha").to_str().unwrap())
                .unwrap()
                .value
                .unwrap()
                .name,
            "其他窗口"
        );
    })
    .unwrap();
}
#[gpui_kit::test]
async fn narrow_page_keeps_forms_tabs_and_scripts_within_content(cx: &mut TestAppContext) {
    let (h, p, _root) = open(cx, 440.).await;
    edit(cx, h, &p, 0).await;
    cx.update_window(h, |_, w, _| {
        for id in ["env-content", "env-name", "env-save"] {
            let b = w.find(id).bounds();
            assert!(
                b.left() >= px(32.) && b.right() <= px(408.),
                "{id} overflow: {b:?}"
            );
        }
        for kind in 0usize..2 {
            let b = w.find(("env-script", kind)).bounds();
            assert!(b.left() >= px(32.) && b.right() <= px(408.));
            assert!(b.size.height >= px(120.));
        }
    })
    .unwrap();
}
#[gpui_kit::test]
async fn project_picker_registers_real_folder_and_cancel_releases_busy_state(
    cx: &mut TestAppContext,
) {
    let (h, p, _root) = open(cx, 1100.).await;
    cx.update_window(h, |_, w, cx| w.click("env-add-project", cx))
        .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    ready(cx, h, &p).await;
    let folder = tempfile::tempdir().unwrap();
    cx.update_window(h, |_, w, cx| w.click("env-add-project", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![folder.path().to_owned()]));
    ready(cx, h, &p).await;
    cx.update_window(h, |_, _, cx| {
        assert_eq!(p.read(cx).projects.len(), 3);
        assert!(p.read(cx).error.is_none());
        assert!(backend::test_services(cx)
            .ext
            .projects
            .registered_paths()
            .unwrap()
            .contains(folder.path().to_str().unwrap()));
    })
    .unwrap();
}
