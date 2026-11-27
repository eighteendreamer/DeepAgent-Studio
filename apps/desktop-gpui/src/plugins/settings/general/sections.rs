use super::{
    super::{controls as ui, copy},
    model::{self, Change},
    view::GeneralPage,
};
use deepagent_app_core::{OutputStyle, TerminalShell};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Textarea,
        switch::Switch,
        Selectable,
    },
    prelude::*,
    *,
};
impl GeneralPage {
    fn common(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut card = ui::card(cx);
        let target = self.pick(
            "general-target",
            v.target.clone(),
            deepagent_app_core::session_state_service::OPEN_TARGETS
                .iter()
                .map(|s| (s.to_string(), s.to_string()))
                .collect(),
            cx,
            |_, s| Change::Target(s),
        );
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
        let language = self.pick(
            "general-language",
            v.ui.language.clone(),
            include_str!("languages.json")
                .parse::<serde_json::Value>()
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|v| (v[0].as_str().unwrap().into(), v[1].as_str().unwrap().into()))
                .collect(),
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
        for (id, key, value, options, field) in [
            (
                "general-follow",
                "followUp",
                v.ui.follow.clone(),
                [("queue", "queue"), ("guide", "guide")],
                0,
            ),
            (
                "general-review",
                "codeReview",
                v.ui.review.clone(),
                [("inline", "inline"), ("split", "split")],
                1,
            ),
        ] {
            let choice = self.pick(
                id,
                value,
                options
                    .map(|(k, l)| {
                        (
                            k.into(),
                            copy::text(&format!("settings.general.generalSection.{l}")).to_string(),
                        )
                    })
                    .into(),
                cx,
                move |v, s| {
                    let mut p = v.ui.clone();
                    if field == 0 {
                        p.follow = s;
                    } else {
                        p.review = s;
                    }
                    Change::Ui(p)
                },
            );
            card = card.child(ui::row(
                copy::text(&format!("settings.general.generalSection.{key}")),
                copy::text(&format!("settings.general.generalSection.{key}Desc")),
                choice,
                cx,
            ));
        }
        card.child(self.local_toggle(
            "general-suggestions",
            copy::text("settings.general.generalSection.suggestions"),
            copy::text("settings.general.generalSection.suggestionsDesc"),
            v.ui.suggestions,
            |v, on| v.suggestions = on,
            cx,
        ))
        .child(ui::row(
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
        let v = self.value.as_ref().unwrap();
        let mut body = div().flex().flex_col().gap_5();
        body = body
            .child(copy::text("settings.general.workMode.title"))
            .child(copy::text("settings.general.workMode.desc"))
            .child(div().flex().gap_3().children(
                [("code", "codeDesc"), ("daily", "dailyDesc")].map(|(mode, desc)| {
                    Button::new(if mode == "code" {
                        "general-code"
                    } else {
                        "general-daily"
                    })
                    .outline()
                    .selected(v.ui.work_mode == mode)
                    .label(copy::text(&format!("settings.general.workMode.{mode}")))
                    .tooltip(copy::text(&format!("settings.general.workMode.{desc}")))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |p, _, w, cx| {
                        if let Some(v) = &p.value {
                            let mut ui = v.ui.clone();
                            ui.work_mode = mode.into();
                            p.save(Change::Ui(ui), w, cx);
                        }
                    }))
                }),
            ));
        let mut permissions = ui::card(cx);
        for (index, key, on) in [
            (0, "default", v.visibility.default_enabled),
            (1, "auto", v.visibility.auto_review_enabled),
            (2, "full", v.visibility.full_access_enabled),
        ] {
            permissions = permissions.child(ui::row(
                copy::text(&format!("settings.general.permissions.{key}")),
                copy::text(&format!("settings.general.permissions.{key}Desc")),
                Switch::new(("general-permission", index as usize))
                    .checked(on)
                    .disabled(self.busy)
                    .accessibility_label(key)
                    .on_click(cx.listener(move |p, on, w, cx| {
                        if let Some(v) = &p.value {
                            let mut next = v.visibility.clone();
                            match index {
                                0 => next.default_enabled = *on,
                                1 => next.auto_review_enabled = *on,
                                _ => next.full_access_enabled = *on,
                            }
                            p.save(Change::Visibility(next), w, cx);
                        }
                    })),
                cx,
            ));
        }
        body=body.child(copy::text("settings.general.permissions.title")).child(permissions)
                .child(ui::card(cx).p_4().gap_3().child("工具权限规则").child("声明式规则，每行一条。支持工具名或 Bash(git:*) 命令前缀。优先级：拒绝 > 询问 > 允许。")
                    .child(div().flex().gap_3().children(["允许 (allow)","询问 (ask)","拒绝 (deny)"].into_iter().enumerate().map(|(index,label)|div().flex_1().min_w_0().child(label).child(Textarea::new(&self.rules[index]).h(px(130.)).disabled(self.busy)))))
                    .child(Button::new("general-rules-save").primary().label("保存规则").disabled(self.busy).on_click(cx.listener(|p,_,w,cx|{let values=p.rules.each_ref().map(|s|s.read(cx).value().lines().map(str::trim).filter(|s|!s.is_empty()).map(str::to_owned).collect());let [allow,ask,deny]=values;p.save(Change::Rules(deepagent_hooks::PermissionRules{allow,ask,deny}),w,cx);}))))
                .child(div().child("高级执行防护").child(div().text_xs().child("选入式安全岗哨，默认关闭。建议性机制，开启后在相应时机调用一次轻量模型判定。")));
        let mut safeguards = ui::card(cx);
        for (index, title, desc, on) in [
            (
                0,
                "停滞/假完成检测",
                "连续工具调用无实际进展或声称完成时检测异常。",
                v.features.stall_detector,
            ),
            (
                1,
                "命令防护",
                "对结构可疑的 shell 命令做模型复审，疑似注入时升级人工审批。",
                v.features.command_guard,
            ),
            (
                2,
                "项目信任网关",
                "未信任项目目录中的 shell 命令升级人工审批。",
                v.features.project_trust,
            ),
            (
                3,
                "对抗式目标验证",
                "由只读怀疑者面板审核目标是否真正达成。",
                v.features.adversarial_verify,
            ),
        ] {
            safeguards = safeguards.child(ui::row(
                title,
                desc,
                Switch::new(("general-safeguard", index as usize))
                    .checked(on)
                    .disabled(self.busy)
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
                    })),
                cx,
            ));
        }
        body = body
            .child(safeguards)
            .child("已信任的项目")
            .child("撤销后，开启信任网关时该目录将重新需要确认。")
            .child(
                ui::card(cx)
                    .when(v.trusted.is_empty(), |d| {
                        d.p_4().child("暂无已信任的项目。")
                    })
                    .children(v.trusted.iter().enumerate().map(|(index, path)| {
                        let path = path.clone();
                        ui::row(
                            path.clone(),
                            "",
                            Button::new(("general-revoke", index))
                                .outline()
                                .label("撤销")
                                .disabled(self.busy)
                                .on_click(cx.listener(move |p, _, w, cx| {
                                    p.save(Change::Revoke(path.clone()), w, cx)
                                })),
                            cx,
                        )
                    })),
            );
        let style = self.pick(
            "general-style",
            v.style.as_str().into(),
            [
                ("default", "默认"),
                ("explanatory", "解释型"),
                ("learning", "学习型"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            cx,
            |_, s| Change::Style(OutputStyle::parse(&s).expect("known style")),
        );
        body = body
            .child(ui::card(cx).child(ui::row(
                "输出风格",
                "内置系统提示风格，切换后自下一次会话生效。",
                style,
                cx,
            )))
            .child(copy::text("settings.general.generalSection.title"))
            .child(self.common(cx));
        body
    }
    pub(super) fn other_settings(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut body = div().flex().flex_col().gap_5();
        let mut popup = ui::card(cx).child(ui::row(
            copy::text("settings.general.popup.shortcut"),
            copy::text("settings.general.popup.shortcutDesc"),
            Button::new("general-popup-set")
                .outline()
                .label(copy::text("settings.general.popup.set"))
                .disabled(true)
                .tooltip("原版尚未接入设置动作"),
            cx,
        ));
        for (id, key, on, update) in [
            (
                "general-long-text",
                "longText",
                v.ui.long_text,
                (|v: &mut model::UiPreferences, on| v.long_text = on)
                    as fn(&mut model::UiPreferences, bool),
            ),
            (
                "general-no-project",
                "noProject",
                v.ui.no_project,
                |v, on| v.no_project = on,
            ),
        ] {
            popup = popup.child(self.local_toggle(
                id,
                copy::text(&format!(
                    "settings.general.{}.{key}",
                    if key == "longText" {
                        "generalSection"
                    } else {
                        "popup"
                    }
                )),
                copy::text(&format!(
                    "settings.general.{}.{key}Desc",
                    if key == "longText" {
                        "generalSection"
                    } else {
                        "popup"
                    }
                )),
                on,
                update,
                cx,
            ));
        }
        body = body
            .child(copy::text("settings.general.popup.title"))
            .child(popup)
            .child(copy::text("settings.general.dictation.title"));
        let mut dictation = ui::card(cx);
        for (id, key) in [("general-hold", "hold"), ("general-dictation", "toggle")] {
            dictation = dictation.child(ui::row(
                copy::text(&format!("settings.general.dictation.{key}")),
                copy::text(&format!("settings.general.dictation.{key}Desc")),
                Button::new(id)
                    .outline()
                    .label(copy::text("settings.general.dictation.set"))
                    .disabled(true)
                    .tooltip("原版尚未接入设置动作"),
                cx,
            ));
        }
        for key in ["dictionary", "recent"] {
            dictation = dictation.child(ui::row(
                copy::text(&format!("settings.general.dictation.{key}")),
                copy::text(&format!("settings.general.dictation.{key}Desc")),
                div(),
                cx,
            ));
        }
        body = body
            .child(dictation)
            .child(copy::text("settings.general.notifications.title"));
        let notification = self.pick(
            "general-notification",
            v.ui.notification.clone(),
            ["always", "unfocused", "never"]
                .map(|k| {
                    (
                        k.into(),
                        copy::text(&format!("settings.general.notifications.{k}")).to_string(),
                    )
                })
                .into(),
            cx,
            |v, s| {
                let mut p = v.ui.clone();
                p.notification = s;
                Change::Ui(p)
            },
        );
        body = body.child(
            ui::card(cx)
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
                .child(self.local_toggle(
                    "general-notify-issue",
                    copy::text("settings.general.notifications.issue"),
                    copy::text("settings.general.notifications.issueDesc"),
                    v.ui.notify_issue,
                    |v, on| v.notify_issue = on,
                    cx,
                )),
        );
        body
    }
}
