use super::view::EnvironmentPage;
use crate::backend;
use gpui_kit::*;

impl EnvironmentPage {
    pub(super) fn add_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择项目文件夹".into()),
        });
        cx.spawn_in(w, async move |page, cx| {
            let result = picker.await;
            let _ = page.update_in(cx, |p, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        p.busy = false;
                        cx.notify();
                        return;
                    };
                    backend::run(
                        w,
                        cx,
                        move |s| backend::environment::add_project(s, &path),
                        |p, r, _, _| {
                            p.busy = false;
                            match r {
                                Ok(projects) => {
                                    p.projects = projects;
                                    p.loaded = true;
                                }
                                Err(e) => p.error = Some(e),
                            }
                        },
                    );
                }
                Ok(Ok(None)) => {
                    p.busy = false;
                    cx.notify();
                }
                _ => {
                    p.busy = false;
                    p.error = Some("无法打开项目文件夹选择器".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
