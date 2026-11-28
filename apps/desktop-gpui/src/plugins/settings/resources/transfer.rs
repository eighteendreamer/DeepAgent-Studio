use super::view::{ResourcesPage, Transfer};
use crate::backend;
use gpui_kit::*;
impl ResourcesPage {
    pub(super) fn install(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.transfers.contains_key(&id) {
            return;
        }
        self.transfers.insert(id.clone(), Transfer::default());
        self.failed.remove(&id);
        let event_id = id.clone();
        let done_id = id.clone();
        backend::stream(
            w,
            cx,
            move |s, send| {
                s.async_runtime
                    .block_on(s.ext.runtime.install(
                        &id,
                        std::sync::Arc::new(move |d, t| {
                            let _ = send.try_send((d, t));
                        }),
                    ))
                    .map_err(|e| e.to_string())
            },
            move |p, (downloaded, total), w, cx| {
                let cancel = if let Some(t) = p.transfers.get_mut(&event_id) {
                    t.ready = true;
                    t.downloaded = downloaded;
                    t.total = total;
                    t.requested && !t.cancelling && !t.committing
                } else {
                    false
                };
                if cancel {
                    p.cancel(event_id.clone(), w, cx);
                }
            },
            move |p, r, w, cx| {
                p.transfers.remove(&done_id);
                match r {
                    Ok(item) => {
                        if let Some(existing) = p.items.iter_mut().find(|r| r.id == item.id) {
                            *existing = item;
                        }
                        p.error = None;
                        crate::feedback::success("资源已安装", w, cx);
                    }
                    Err(e) if e == "download cancelled" => {
                        crate::feedback::success("下载已取消，临时文件已清理", w, cx)
                    }
                    Err(e) => {
                        p.failed.insert(done_id);
                        p.error = Some(e);
                        crate::feedback::error("资源安装失败，可重试", w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
    pub(super) fn cancel(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.transfers.get_mut(&id) else {
            return;
        };
        t.requested = true;
        if !t.ready || t.cancelling || t.committing {
            cx.notify();
            return;
        }
        t.cancelling = true;
        let done_id = id.clone();
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.runtime.cancel(&id))
                    .map_err(|e| e.to_string())
            },
            move |p, r, w, cx| {
                if let Some(t) = p.transfers.get_mut(&done_id) {
                    t.cancelling = false;
                    match r {
                        Ok(cancelled) => {
                            if !cancelled {
                                t.committing = true;
                            }
                        }
                        Err(e) => {
                            t.requested = false;
                            p.error = Some(e);
                            crate::feedback::error("取消下载失败", w, cx);
                        }
                    }
                }
            },
        );
        cx.notify();
    }
}
