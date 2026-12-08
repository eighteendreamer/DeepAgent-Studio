use super::{
    super::{controls as ui, copy},
    model::Change,
    view::GeneralPage,
};
use deepagent_app_core::{OutputStyle, TerminalShell};
use gpui_kit::{
    assets::IconName,
    base::{Disableable, FocusableExt},
    component::{
        button::Button,
        input::Textarea,
        menu::{DropdownMenu, PopupMenuItem},
        switch::Switch,
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

fn target_icon(target: &str) -> (IconName, Hsla) {
    match target {
        "VS Code" => (IconName::CodeXml, rgb(0x3b82f6).into()),
        "Visual Studio" => (IconName::CodeXml, rgb(0x9333ea).into()),
        "Cursor" => (IconName::SquarePen, rgb(0x6366f1).into()),
        "Zed" => (IconName::Cpu, rgb(0xd97706).into()),
        "Antigravity" => (IconName::Compass, rgb(0xf97316).into()),
        "File Explorer" => (IconName::Folder, rgb(0xeab308).into()),
        "Terminal" => (IconName::SquareTerminal, rgb(0x64748b).into()),
        "WSL" => (IconName::Server, rgb(0xea580c).into()),
        _ => (IconName::Monitor, rgb(0x6b7280).into()),
    }
}

impl GeneralPage {
    fn work_mode_section(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let cards = [
            (
                "general-code",
                "code",
                "codeDesc",
                IconName::CodeXml,
                v.ui.work_mode == "code",
            ),
            (
                "general-daily",
                "daily",
                "dailyDesc",
                IconName::MessageSquare,
                v.ui.work_mode == "daily",
            ),
        ]
        .map(|(id, mode, desc, icon, selected)| {
            let label = copy::text(&format!("settings.general.workMode.{mode}"));
            let sub = copy::text(&format!("settings.general.workMode.{desc}"));
            let accent = cx.theme().primary;
            div()
                .id(id)
                .test_support()
                .flex_1()
                .min_w_0()
                .rounded_xl()
                .p_4()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().muted)
                .cursor_pointer()
                .on_click(cx.listener(move |p, _, w, cx| {
                    if let Some(v) = &p.value {
                        if v.ui.work_mode == mode {
                            return;
                        }
                        let mut ui = v.ui.clone();
                        ui.work_mode = mode.into();
                        p.save(Change::Ui(ui), w, cx);
                    }
                }))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(
                            div()
                                .size(px(32.))
                                .rounded_lg()
                                .border_1()
                                .border_color(cx.theme().border)
                                .bg(crate::theme::card(cx))
                                .shadow_xs()
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(Icon::new(icon).size_4().text_color(cx.theme().foreground)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(cx.theme().foreground)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(sub),
                                ),
                        )
                        .child(
                            div().pt_1().child(
                                div()
                                    .size(px(18.))
                                    .rounded_full()
                                    .border(px(5.))
                                    .border_color(if selected { accent } else { cx.theme().border })
                                    .when(selected, |d| d.bg(crate::theme::card(cx))),
                            ),
                        ),
                )
        });
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                copy::text("settings.general.workMode.title"),
                Some(copy::text("settings.general.workMode.desc")),
                cx,
            ))
            .child(div().flex().gap_4().children(cards))
    }

    fn permissions_section(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut permissions = ui::card(cx);
        let items = [
            (0usize, "default", v.visibility.default_enabled),
            (1, "auto", v.visibility.auto_review_enabled),
            (2, "full", v.visibility.full_access_enabled),
        ];
        for (index, key, on) in items {
            let toggle = Switch::new(("general-permission", index))
                .focus_ring(false)
                .checked(on)
                .accessibility_label(key)
                .on_click(cx.listener(move |p, on, w, cx| {
                    if let Some(v) = &p.value {
                        let mut next = v.visibility.clone();
                        match index {
                            0 => next.default_enabled = *on,
                            1 => next.auto_review_enabled = *on,
                            _ => next.full_access_enabled = *on,
                        }
                        if !next.default_enabled
                            && !next.auto_review_enabled
                            && !next.full_access_enabled
                        {
                            return;
                        }
                        p.save(Change::Visibility(next), w, cx);
                    }
                }));
            let title = copy::text(&format!("settings.general.permissions.{key}"));
            let desc = copy::text(&format!("settings.general.permissions.{key}Desc"));
            permissions = permissions.child(if index == 2 {
                ui::last_top_row(title, desc, toggle, cx)
            } else {
                ui::top_row(title, desc, toggle, cx)
            });
        }

        let rule_columns = [
            (0usize, "允许 (allow)", rgb(0x16a34a)),
            (1, "询问 (ask)", rgb(0xd97706)),
            (2, "拒绝 (deny)", rgb(0xdc2626)),
        ]
        .map(|(index, label, color)| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color)
                        .child(label),
                )
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .child(
                            Textarea::new(&self.rules[index])
                                .accessibility_id(format!("general-rules-{index}"))
                                .h(px(108.)),
                        ),
                )
        });

        let code_chip = |label: &'static str, cx: &App| {
            div()
                .px_1()
                .rounded_xs()
                .bg(cx.theme().muted)
                .font_family(cx.theme().mono_font_family.clone())
                .text_xs()
                .text_color(cx.theme().foreground)
                .child(label)
        };

        let rules_card = ui::card(cx)
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("工具权限规则"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_y(px(2.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("声明式规则，每行一条。支持 ")
                            .child(code_chip("工具名", cx))
                            .child("（如 ")
                            .child(code_chip("WebFetch", cx))
                            .child("）或 ")
                            .child(code_chip("Bash(git:*)", cx))
                            .child(" 命令前缀。优先级：拒绝 > 询问 > 允许。"),
                    ),
            )
            .child(div().flex().gap_3().children(rule_columns));

        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                copy::text("settings.general.permissions.title"),
                None,
                cx,
            ))
            .child(permissions)
            .child(div().mt_5().child(rules_card))
    }

    fn safeguards_section(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut safeguards = ui::card(cx);
        let rows = [
            (
                0usize,
                "停滞/假完成检测",
                "终答时审查是否“只声称完成但无实际证据”，命中时注入一次建议提醒让模型继续。",
                v.features.stall_detector,
            ),
            (
                1,
                "命令注入检测（LLM）",
                "对结构可疑的 shell 命令做一次模型复审，疑似注入/渗出时升级为人工审批。",
                v.features.command_guard,
            ),
            (
                2,
                "项目信任网关",
                "未信任的项目目录下，即使是白名单命令也将 bash/shell 升级为人工审批。",
                v.features.project_trust,
            ),
            (
                3,
                "对抗式目标验证",
                "任务改动文件并声称完成后，由一个只读“怀疑者面板”审核目标是否真正达成（多数驳回）。",
                v.features.adversarial_verify,
            ),
        ];
        for (index, title, desc, on) in rows {
            let toggle = Switch::new(("general-safeguard", index))
                .focus_ring(false)
                .checked(on)
                .accessibility_label(title)
                .on_click(cx.listener(move |p, on, w, cx| {
                    if let Some(v) = &p.value {
                        let mut next = v.features;
                        match index {
                            0 => next.stall_detector = *on,
                            1 => next.command_guard = *on,
                            2 => next.project_trust = *on,
                            _ => next.adversarial_verify = *on,
                        }
                        p.save(Change::Features(next), w, cx);
                    }
                }));
            safeguards = safeguards.child(if index == 3 {
                ui::last_top_row(title, desc, toggle, cx)
            } else {
                ui::top_row(title, desc, toggle, cx)
            });
        }

        let trusted_card = ui::card(cx)
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("已信任的项目"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "你通过信任弹框授予信任的项目目录（子目录自动继承，不单列）。撤销后，开启信任网关时该目录将重新需要确认。",
                            ),
                    ),
            )
            .when(v.trusted.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("暂无已信任的项目。"),
                )
            })
            .when(!v.trusted.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(v.trusted.iter().enumerate().map(|(index, path)| {
                            let path = path.clone();
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(cx.theme().border)
                                .px_3()
                                .py_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .child(path.clone()),
                                )
                                .child(
                                    Button::new(("general-revoke", index))
                                        .outline()
                                        .label("撤销")
                                        .on_click(cx.listener(move |p, _, w, cx| {
                                            p.save(Change::Revoke(path.clone()), w, cx)
                                        })),
                                )
                        })),
                )
            });

        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                "高级执行防护",
                Some(
                    "选入式安全岗哨，默认关闭。均为“宁可漏过不可误杀”的建议性机制（fail-open，不会阻断 run）。开启后会在相应时机额外调用一次轻量模型判定。"
                        .into(),
                ),
                cx,
            ))
            .child(safeguards)
            .child(div().mt_4().child(trusted_card))
    }

    fn output_style_section(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let style = ui::segmented(
            "general-style",
            v.style.as_str(),
            &[
                ("default", "默认".into()),
                ("explanatory", "解释型".into()),
                ("learning", "学习型".into()),
            ],
            false,
            cx,
            |p, key, w, cx| {
                let next = OutputStyle::parse(key).expect("known output style");
                if p.value.as_ref().is_some_and(|v| v.style == next) {
                    return;
                }
                p.save(Change::Style(next), w, cx);
            },
        );
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                "输出风格",
                Some("内置系统提示风格，切换后自下一次会话生效（注入稳定可缓存的风格块）。".into()),
                cx,
            ))
            .child(ui::card(cx).child(ui::last_row(
                "回复风格",
                "默认：由基座提示词控制；解释型：边交付边补“为何”洞见；学习型：教学式讲解概念与思路。",
                style,
                cx,
            )))
    }

    fn target_dropdown(&self, current: String, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let (icon, color) = target_icon(&current);
        let selected = current.clone();
        Button::new("general-target")
            .outline()
            .icon(Icon::new(icon).size_4().text_color(color))
            .label(current)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for target in deepagent_app_core::session_state_service::OPEN_TARGETS {
                    let page = page.clone();
                    let key = (*target).to_string();
                    let (icon, color) = target_icon(target);
                    menu = menu.item(
                        PopupMenuItem::new(*target)
                            .icon(Icon::new(icon).size_4().text_color(color))
                            .checked(*target == selected)
                            .on_click(move |_, w, cx| {
                                let _ = page.update(cx, |p, cx| {
                                    p.save(Change::Target(key.clone()), w, cx);
                                });
                            }),
                    );
                }
                menu
            })
    }

    fn common(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut card = ui::card(cx);
        let target = self.target_dropdown(v.target.clone(), cx);
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.defaultTarget"),
            copy::text("settings.general.generalSection.defaultTargetDesc"),
            target,
            cx,
        ));
        let env = self.pick(
            "general-env",
            v.ui.agent_env.clone(),
            ["Windows 原生", "适用于 Linux 的 Windows 子系统"]
                .map(|s| (s.into(), s.into()))
                .into(),
            cx,
            |v, s| {
                let mut p = v.ui.clone();
                p.agent_env = s;
                Change::Ui(p)
            },
        );
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.agentEnv"),
            copy::text("settings.general.generalSection.agentEnvDesc"),
            env,
            cx,
        ));
        let shell = self.pick(
            "general-shell",
            v.shell.label().into(),
            [
                ("powershell", "PowerShell"),
                ("command_prompt", "Command Prompt"),
                ("git_bash", "Git Bash"),
                ("wsl", "WSL"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            cx,
            |_, s| Change::Shell(TerminalShell::parse(&s).expect("known shell")),
        );
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.shell"),
            copy::text("settings.general.generalSection.shellDesc"),
            shell,
            cx,
        ));
        let mut language_options = vec![("auto".to_string(), "自动检测".to_string())];
        language_options.extend(
            include_str!("languages.json")
                .parse::<serde_json::Value>()
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|v| (v[0].as_str().unwrap().into(), v[1].as_str().unwrap().into())),
        );
        let language = self.pick(
            "general-language",
            v.ui.language.clone(),
            language_options,
            cx,
            |v, s| {
                let mut p = v.ui.clone();
                p.language = s;
                Change::Ui(p)
            },
        );
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.language"),
            copy::text("settings.general.generalSection.languageDesc"),
            language,
            cx,
        ));
        card = card.child(self.local_toggle(
            "general-long-text",
            copy::text("settings.general.generalSection.longText"),
            copy::text("settings.general.generalSection.longTextDesc"),
            v.ui.long_text,
            |v, on| v.long_text = on,
            cx,
        ));
        let follow = ui::segmented(
            "general-follow",
            &v.ui.follow,
            &[
                ("queue", copy::text("settings.general.generalSection.queue")),
                ("guide", copy::text("settings.general.generalSection.guide")),
            ],
            false,
            cx,
            |p, key, w, cx| {
                if let Some(v) = &p.value {
                    if v.ui.follow == key {
                        return;
                    }
                    let mut next = v.ui.clone();
                    next.follow = key.into();
                    p.save(Change::Ui(next), w, cx);
                }
            },
        );
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.followUp"),
            copy::text("settings.general.generalSection.followUpDesc"),
            follow,
            cx,
        ));
        let review = ui::segmented(
            "general-review",
            &v.ui.review,
            &[
                (
                    "inline",
                    copy::text("settings.general.generalSection.inline"),
                ),
                ("split", copy::text("settings.general.generalSection.split")),
            ],
            false,
            cx,
            |p, key, w, cx| {
                if let Some(v) = &p.value {
                    if v.ui.review == key {
                        return;
                    }
                    let mut next = v.ui.clone();
                    next.review = key.into();
                    p.save(Change::Ui(next), w, cx);
                }
            },
        );
        card = card.child(ui::row(
            copy::text("settings.general.generalSection.codeReview"),
            copy::text("settings.general.generalSection.codeReviewDesc"),
            review,
            cx,
        ));
        card.child(self.local_toggle(
            "general-suggestions",
            copy::text("settings.general.generalSection.suggestions"),
            copy::text("settings.general.generalSection.suggestionsDesc"),
            v.ui.suggestions,
            |v, on| v.suggestions = on,
            cx,
        ))
        .child(ui::last_row(
            copy::text("settings.general.generalSection.import"),
            copy::text("settings.general.generalSection.importDesc"),
            Button::new("general-import")
                .outline()
                .label(copy::text("settings.general.generalSection.importBtn"))
                .disabled(true)
                .tooltip("原版尚未接入导入动作"),
            cx,
        ))
    }

    pub(super) fn execution_settings(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_10()
            .child(self.work_mode_section(cx))
            .child(self.permissions_section(cx))
            .child(self.safeguards_section(cx))
            .child(self.output_style_section(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::section_header(
                        copy::text("settings.general.generalSection.title"),
                        None,
                        cx,
                    ))
                    .child(self.common(cx)),
            )
    }

    pub(super) fn other_settings(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let badge = |label: SharedString, cx: &App| {
            div()
                .px_2()
                .py(px(2.))
                .rounded_md()
                .bg(cx.theme().muted)
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label)
        };
        let popup = ui::card(cx)
            .child(ui::row(
                copy::text("settings.general.popup.shortcut"),
                copy::text("settings.general.popup.shortcutDesc"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(badge(copy::text("settings.general.popup.disabled"), cx))
                    .child(
                        Button::new("general-popup-set")
                            .outline()
                            .label(copy::text("settings.general.popup.set"))
                            .disabled(true)
                            .tooltip("原版尚未接入设置动作"),
                    ),
                cx,
            ))
            .child(self.last_local_toggle(
                "general-no-project",
                copy::text("settings.general.popup.noProject"),
                copy::text("settings.general.popup.noProjectDesc"),
                v.ui.no_project,
                |v, on| v.no_project = on,
                cx,
            ));

        let mut dictation = ui::card(cx);
        for (id, key) in [("general-hold", "hold"), ("general-dictation", "toggle")] {
            dictation = dictation.child(ui::row(
                copy::text(&format!("settings.general.dictation.{key}")),
                copy::text(&format!("settings.general.dictation.{key}Desc")),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(badge(copy::text("settings.general.dictation.off"), cx))
                    .child(
                        Button::new(id)
                            .outline()
                            .label(copy::text("settings.general.dictation.set"))
                            .disabled(true)
                            .tooltip("原版尚未接入设置动作"),
                    ),
                cx,
            ));
        }
        dictation = dictation
            .child(ui::row(
                copy::text("settings.general.dictation.dictionary"),
                copy::text("settings.general.dictation.dictionaryDesc"),
                Icon::new(IconName::ChevronDown)
                    .size_4()
                    .text_color(cx.theme().muted_foreground),
                cx,
            ))
            .child(ui::last_row(
                copy::text("settings.general.dictation.recent"),
                copy::text("settings.general.dictation.recentDesc"),
                div(),
                cx,
            ));

        let notification = ui::segmented(
            "general-notification",
            &v.ui.notification,
            &[
                (
                    "always",
                    copy::text("settings.general.notifications.always"),
                ),
                (
                    "unfocused",
                    copy::text("settings.general.notifications.unfocused"),
                ),
                ("never", copy::text("settings.general.notifications.never")),
            ],
            false,
            cx,
            |p, key, w, cx| {
                if let Some(v) = &p.value {
                    if v.ui.notification == key {
                        return;
                    }
                    let mut next = v.ui.clone();
                    next.notification = key.into();
                    p.save(Change::Ui(next), w, cx);
                }
            },
        );
        let notifications_card = ui::card(cx)
            .child(ui::row(
                copy::text("settings.general.notifications.turnDone"),
                copy::text("settings.general.notifications.turnDoneDesc"),
                notification,
                cx,
            ))
            .child(self.local_toggle(
                "general-notify-permission",
                copy::text("settings.general.notifications.permission"),
                copy::text("settings.general.notifications.permissionDesc"),
                v.ui.notify_permission,
                |v, on| v.notify_permission = on,
                cx,
            ))
            .child(self.last_local_toggle(
                "general-notify-issue",
                copy::text("settings.general.notifications.issue"),
                copy::text("settings.general.notifications.issueDesc"),
                v.ui.notify_issue,
                |v, on| v.notify_issue = on,
                cx,
            ));

        div()
            .flex()
            .flex_col()
            .gap_10()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::section_header(
                        copy::text("settings.general.popup.title"),
                        None,
                        cx,
                    ))
                    .child(popup),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::section_header(
                        copy::text("settings.general.dictation.title"),
                        None,
                        cx,
                    ))
                    .child(dictation),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::section_header(
                        copy::text("settings.general.notifications.title"),
                        None,
                        cx,
                    ))
                    .child(notifications_card),
            )
    }
}
