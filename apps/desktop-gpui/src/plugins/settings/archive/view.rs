use super::super::{controls as ui, copy};
use crate::backend;
use deepagent_app_core::ArchivedConversationDto;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct ArchivePage {
    entries: Vec<ArchivedConversationDto>,
    busy: bool,
    error: Option<String>,
}
impl ArchivePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            entries: Vec::new(),
            busy: false,
            error: None,
        };
        page.load(window, cx);
        page
    }
    pub(super) fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            window,
            cx,
            |s| s.archives.list().map_err(|e| e.to_string()),
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.entries = v;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
    }
    fn change(
        &mut self,
        id: Option<String>,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        backend::run(
            window,
            cx,
            move |s| {
                match id {
                    Some(id) => {
                        if restore {
                            s.archives.unarchive_session(&id)
                        } else {
                            s.archives.delete_archived_session(&id)
                        }
                        .map_err(|e| e.to_string())?;
                    }
                    None => {
                        s.archives.delete_all().map_err(|e| e.to_string())?;
                    }
                }
                s.archives.list().map_err(|e| e.to_string())
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.entries = v;
                        p.error = None;
                        crate::feedback::success("操作成功", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
    }
}
fn date(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|v| {
            v.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y年%m月%d日 %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
impl Render for ArchivePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = ui::body()
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("archive-refresh")
                            .ghost()
                            .label("刷新")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                    )
                    .when(self.entries.iter().any(|v| v.deleted_at.is_none()), |d| {
                        d.child(
                            Button::new("archive-delete-all")
                                .danger()
                                .label(copy::text("settings.archive.deleteAll"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|p, _, w, cx| p.change(None, false, w, cx))),
                        )
                    }),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .when(self.entries.is_empty() && !self.busy, |d| {
                d.child(
                    ui::card(cx)
                        .p_4()
                        .child(copy::text("settings.archive.noArchivedChats")),
                )
            })
            .children(self.entries.iter().enumerate().map(|(index, entry)| {
                let delete_id = entry.session_id.clone();
                let restore_id = delete_id.clone();
                let title = entry
                    .title
                    .clone()
                    .unwrap_or_else(|| copy::text("settings.archive.untitled").to_string());
                let description = format!(
                    "{} • {}",
                    date(entry.deleted_at.unwrap_or(entry.archived_at)),
                    entry
                        .project
                        .clone()
                        .unwrap_or_else(
                            || copy::text("settings.archive.unknownProject").to_string()
                        )
                );
                ui::card(cx).child(ui::row(
                    title,
                    description,
                    div()
                        .flex()
                        .gap_2()
                        .when(entry.deleted_at.is_none(), |d| {
                            d.child(
                                Button::new(("archive-delete", index))
                                    .ghost()
                                    .label("删除")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |p, _, w, cx| {
                                        p.change(Some(delete_id.clone()), false, w, cx)
                                    })),
                            )
                        })
                        .child(
                            Button::new(("archive-restore", index))
                                .outline()
                                .label(copy::text("settings.archive.unarchive"))
                                .disabled(self.busy)
                                .on_click(cx.listener(move |p, _, w, cx| {
                                    p.change(Some(restore_id.clone()), true, w, cx)
                                })),
                        ),
                    cx,
                ))
            }));
        ui::page("archive-page", copy::text("settings.archive.title"), cx).child(content)
    }
}
