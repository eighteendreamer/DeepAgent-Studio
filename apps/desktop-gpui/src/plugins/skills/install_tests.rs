use super::Install;
use crate::{backend, plugins::skills::tests::open};
use gpui_kit::{
    component::WindowExt,
    test::{TestAppContextExt, TestWindowExt},
    AppContext, ParentElement, TestAppContext,
};
use std::{io::Write, sync::Arc, time::Duration};

#[gpui_kit::test]
async fn scan_error_cannot_install_and_review_must_settle_before_confirmation(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1100.).await;
    let editor = cx
        .update_window(h, |_, w, cx| {
            // The URL parser rejects this before any network request or AI call.
            let editor = cx.new(|cx| {
                Install::new(
                    "https://example.invalid/skill".into(),
                    page.downgrade(),
                    w,
                    cx,
                )
            });
            let content = editor.clone();
            w.open_dialog(cx, move |d, _, cx| {
                crate::theme::dialog(d, cx)
                    .centered()
                    .title("安装测试技能")
                    .child(content.clone())
            });
            editor
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !editor.read(cx).scanning)
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(editor.read(cx).error.is_some());
        assert_eq!(w.find("skill-install-confirm").disabled(), Some(true));
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("fixture.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        zip.start_file(
            "confirmed/SKILL.md",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"---\nname: confirmed\ndescription: test fixture\n---\n# Confirmed body")
            .unwrap();
        zip.finish().unwrap();
        let prepared = Arc::new(backend::skills::scan_zip(&path).unwrap());
        editor.update(cx, |p, cx| {
            p.package = Some(prepared);
            p.error = None;
            p.reviewing = true;
            p.confirm(w, cx);
            cx.notify();
        });
        assert!(!editor.read(cx).installing);
        assert!(backend::test_services(cx)
            .skills
            .registry
            .lock()
            .unwrap()
            .list()
            .is_empty());
        editor.update(cx, |p, cx| {
            p.reviewing = false;
            cx.notify();
        });
        w.render_frame(cx);
        assert_ne!(w.find("skill-install-confirm").disabled(), Some(true));
        w.click("skill-install-confirm", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| editor.read(cx).closed)
        .await;
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    cx.update(|cx| {
        assert!(
            backend::skills::activate(&backend::test_services(cx), "confirmed")
                .unwrap()
                .contains("Confirmed body")
        );
        assert!(page.read(cx).items.iter().any(|s| s.id == "confirmed"));
    });
}
