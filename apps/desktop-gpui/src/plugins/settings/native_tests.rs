use gpui_kit::{
    component::WindowExt,
    point, px,
    test::{TestAppContextExt, TestWindowExt},
    AppContext, TestAppContext,
};
use std::time::Duration;

#[gpui_kit::test]
async fn archive_controls_restore_and_recycle_only_the_isolated_session(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    let id = cx
        .update_window(handle, |_, _, cx| {
            use deepagent_core::clock::{Clock, SystemClock};
            let s = crate::backend::test_services(cx);
            let id = deepagent_core::id::SessionId::new();
            deepagent_persistence::event_store::EventStore::new(&s.db)
                .create_session(id, Some("隔离归档测试"), SystemClock.now())
                .unwrap();
            assert!(s.archives.archive_session(&id.to_string()).unwrap());
            id.to_string()
        })
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.archive", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("archive-restore", 0usize)).is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| w.click(("archive-restore", 0usize), cx))
        .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("archive-restore", 0usize)).is_none()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        let s = crate::backend::test_services(cx);
        assert!(!s.archives.is_archived(&id).unwrap());
        s.archives.archive_session(&id).unwrap();
        w.click("archive-refresh", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("archive-delete", 0usize)).is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| w.click(("archive-delete", 0usize), cx))
        .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx).archives.list().unwrap()[0]
            .deleted_at
            .is_some()
            && w.try_find(("archive-delete", 0usize)).is_none()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert!(crate::backend::test_services(cx)
            .archives
            .require_active(&id)
            .is_err());
        w.click(("archive-restore", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("archive-restore", 0usize)).is_none()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        let s = crate::backend::test_services(cx);
        assert!(s.archives.require_active(&id).is_ok());
        s.archives.archive_session(&id).unwrap();
        w.click("archive-refresh", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("archive-delete-all").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| w.click("archive-delete-all", cx))
        .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx).archives.list().unwrap()[0]
            .deleted_at
            .is_some()
            && w.try_find("archive-delete-all").is_none()
    })
    .await;
}

#[gpui_kit::test]
async fn usage_nonzero_ledger_filters_and_calendar_keyboard_stays_on_native_controls(
    cx: &mut TestAppContext,
) {
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    cx.update_window(handle,|_,_,cx|{
        let s=crate::backend::test_services(cx);
        s.db.with_conn(|conn|conn.execute("INSERT INTO sessions (id,title,mode,created_at,updated_at) VALUES ('usage-ui-fixture','fixture','normal',0,0)",[]).map(|_|()).map_err(|e|deepagent_core::error::CoreError::Persistence(e.to_string()))).unwrap();
        s.costs.record(deepagent_app_core::cost_service::CostRecordRequest{session_id:"usage-ui-fixture".into(),model:"fixture-model".into(),input_tokens:100,output_tokens:20,cache_hit_tokens:80,cache_miss_tokens:20,total_tokens:120}).unwrap();
    }).unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("usage-range-total").label() == Some("120")
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert!(w.try_find("usage-reload").is_none());
        assert!(w.try_find("usage-retry").is_none());
        let day = w.find("usage-day-panel").bounds();
        let trend = w.find("usage-trend-panel").bounds();
        assert!(trend.left() >= day.right() + px(15.));
        assert!((trend.top() - day.top()).abs() < px(1.));
        assert!(w.find("usage-calendar-grid").bounds().size.width >= px(620.));
        assert!(
            w.find("usage-trend-value-axis").bounds().left()
                >= w.find("usage-trend-plot").bounds().right()
        );
        w.click("usage-model", cx);
        w.within("popup-menu").click(1usize, cx);
        assert_eq!(w.find("usage-range-total").label(), Some("120"));
        let today = jiff::Zoned::now().date();
        let first = jiff::civil::Date::new(today.year(), 1, 1).unwrap();
        let index =
            today.day_of_year() as usize - 1 + first.weekday().to_monday_zero_offset() as usize;
        w.click(("usage-day", index), cx);
        w.press("left", cx);
        w.press("enter", cx);
        use jiff::ToSpan;
        let expected = today.checked_sub(7.days()).unwrap().to_string();
        assert_eq!(
            w.find("usage-selected-day").label(),
            Some(expected.as_str())
        );
        assert_eq!(w.find(("usage-day", index - 7)).focused(), Some(true));
    })
    .unwrap();
    for (width, stacked) in [(640., true), (1440., false)] {
        cx.simulate_window_resize(handle, gpui_kit::size(px(width), px(1600.)));
        cx.wait_for(handle, Duration::from_secs(5), |w, _| {
            let day = w.find("usage-day-panel").bounds();
            let trend = w.find("usage-trend-panel").bounds();
            if stacked {
                (trend.left() - day.left()).abs() < px(1.) && trend.top() >= day.bottom()
            } else {
                trend.left() >= day.right() + px(15.)
                    && (trend.top() - day.top()).abs() < px(1.)
                    && w.find("usage-calendar-grid").bounds().size.width > px(800.)
            }
        })
        .await;
    }
}

#[gpui_kit::test]
async fn model_registry_editor_virtualizes_and_saves_without_model_requests(
    cx: &mut TestAppContext,
) {
    use deepagent_app_core::harness_model_service::HarnessProviderInput;
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    let provider_index = cx
        .update_window(handle, |_, _, cx| {
            let s = crate::backend::test_services(cx);
            s.models
                .save_provider(HarnessProviderInput {
                    id: Some("native-model-fixture".into()),
                    channel: "Fixture".into(),
                    logo: String::new(),
                    website_url: Some("https://example.test".into()),
                    model_url: "https://example.test/v1".into(),
                    protocol: "chat_completions".into(),
                    balance_kind: "none".into(),
                    enabled: true,
                    api_key: None,
                })
                .unwrap();
            let rows = (0..1500)
                .map(|i| deepagent_persistence::harness_registry::HarnessModel {
                    provider_id: "native-model-fixture".into(),
                    model_name: format!("model-{i:04}"),
                    display_name: format!("Fixture {i:04}"),
                    protocol: None,
                    context_window: 128000,
                    output_limit: 8000,
                    capabilities: r#"{"reasoning_efforts":false}"#.into(),
                    active: false,
                })
                .collect::<Vec<_>>();
            s.db.save_harness_models("native-model-fixture", &rows)
                .unwrap();
            s.models
                .list_providers()
                .unwrap()
                .iter()
                .position(|p| p.id == "native-model-fixture")
                .unwrap()
        })
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.models", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("models-provider", provider_index)).is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click(("models-provider", provider_index), cx);
        assert!(w.try_find(("model-edit", 0usize)).is_some());
        assert!(
            w.try_find(("model-edit", 1000usize)).is_none(),
            "large lists must only render visible rows"
        );
        w.click(("model-edit", 0usize), cx);
        w.click("model-name", cx);
        w.press("ctrl-a", cx);
        w.input("Updated fixture", cx);
        w.click("model-output", cx);
        w.press("ctrl-a", cx);
        w.input("4294967296", cx);
        w.click("model-save", cx);
        assert!(
            w.find("model-editor").visible(),
            "invalid capacity must keep the draft open"
        );
        w.click("model-output", cx);
        w.press("ctrl-a", cx);
        w.input("16000", cx);
        w.click("model-save", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("model-editor").is_none()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        let s = crate::backend::test_services(cx);
        let rows = s.models.list_models("native-model-fixture").unwrap();
        assert_eq!(rows[0].display_name, "Updated fixture");
        assert_eq!(rows[0].output_limit, 16000);
        assert_eq!(
            rows[0].reasoning_efforts,
            Some(deepagent_models::thinking::ReasoningEfforts::Disabled)
        );
        w.click(("model-active", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .models
            .list_models("native-model-fixture")
            .unwrap()[0]
            .active
            && w.find("models-provider-edit").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("models-provider-edit", cx);
        w.click("provider-name", cx);
        w.press("ctrl-a", cx);
        w.input("Changed fixture", cx);
        w.click("provider-save", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("provider-editor").is_none()
    })
    .await;
    cx.update_window(handle, |_, _, cx| {
        assert_eq!(
            crate::backend::test_services(cx)
                .models
                .list_providers()
                .unwrap()
                .into_iter()
                .find(|p| p.id == "native-model-fixture")
                .unwrap()
                .channel,
            "Changed fixture"
        )
    })
    .unwrap();
}

#[gpui_kit::test]
async fn general_loaded_controls_write_shared_settings_and_keep_rules(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_with_height(cx, 2400.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.general", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("general-code").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("general-daily", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .ui_preferences::<serde_json::Value>("general")
            .unwrap()
            .get("work_mode")
            .and_then(|v| v.as_str())
            == Some("daily")
            && w.find("general-daily").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.scroll(
            "general-code",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-500.))),
            cx,
        );
        w.click(("general-safeguard", 1usize), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        crate::backend::test_services(cx)
            .settings
            .execution_features()
            .command_guard
    })
    .await;
    cx.update_window(handle, |_, _, cx| {
        let s = crate::backend::test_services(cx);
        assert!(s.settings.permission_rules().unwrap().deny.is_empty());
        assert!(!s.settings.execution_features().stall_detector);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn config_engine_keyboard_reorders_and_blur_saves_budget(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_with_height(cx, 2600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.config", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("config-catalog").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("config-engine-grip-deepseek", cx);
        w.press("down", cx);
        assert_eq!(w.find("config-engine-grip-deepseek").focused(), Some(true));
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .settings
            .web_search_settings()
            .unwrap()
            .engines[1]
            .id
            == deepagent_app_core::WebSearchEngineId::Deepseek
            && w.find("config-engine-grip-deepseek").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(w.find("config-engine-grip-deepseek").focused(), Some(true));
        w.press("down", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .settings
            .web_search_settings()
            .unwrap()
            .engines[2]
            .id
            == deepagent_app_core::WebSearchEngineId::Deepseek
            && w.find("config-engine-grip-deepseek").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.scroll(
            "config-page",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-700.))),
            cx,
        );
        w.click("config-budget", cx);
        w.press("ctrl-a", cx);
        w.input("12000", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        crate::backend::test_services(cx)
            .settings
            .skill_catalog_char_budget()
            .unwrap()
            == 12000
    })
    .await;
    cx.update_window(handle, |_, _, cx| {
        let s = crate::backend::test_services(cx);
        assert!(s.settings.skill_install_ai_review_enabled().unwrap());
        assert_eq!(s.settings.tool_search_auto_threshold().unwrap(), 8000);
    })
    .unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.scroll(
            "config-page",
            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(700.))),
            cx,
        );
        w.click(("config-engine-enabled", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("config-anysearch-key").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("config-anysearch-key", cx);
        w.input("synthetic-ui-key-not-a-credential", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .settings
            .anysearch_api_key()
            .unwrap()
            .is_some()
            && w.find("config-key-clear").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("config-anysearch-key", cx);
        assert_eq!(
            w.focused_input(cx).unwrap().value(cx).as_ref(),
            "",
            "saved keys must not be read back into the native input"
        );
        w.click("config-key-clear", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        crate::backend::test_services(cx)
            .settings
            .anysearch_api_key()
            .unwrap()
            .is_none()
    })
    .await;
}

#[gpui_kit::test]
async fn personalization_real_controls_persist_and_navigation_keeps_saved_value(
    cx: &mut TestAppContext,
) {
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.personalize", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("personalize-reset").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click_at("personalize-name", point(px(120.), px(15.)), cx);
        w.input("原生测试", cx);
        assert_eq!(w.find("personalize-name-save").disabled(), None);
        w.press("enter", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        crate::backend::test_services(cx)
            .settings
            .welcome_name()
            .unwrap()
            == "原生测试"
            && w.find("personalize-reset").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        let s = crate::backend::test_services(cx);
        assert_eq!(s.settings.welcome_name().unwrap(), "原生测试");
        assert_eq!(w.find("personalize-name-save").disabled(), Some(true));
        w.click("personalize-instructions", cx);
        w.input("尚未保存的指令草稿", cx);
        w.click("personalize-memory", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("personalize-reset").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("personalize-instructions", cx);
        assert_eq!(
            w.focused_input(cx).unwrap().value(cx).as_ref(),
            "尚未保存的指令草稿",
            "saving a memory toggle must not overwrite unsaved instructions"
        );
        w.click("personalize-instructions-save", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        crate::backend::test_services(cx)
            .settings
            .personalization()
            .unwrap()
            .custom_instructions
            == "尚未保存的指令草稿"
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("nav-chat", cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn git_save_normalizes_prefix_and_reload_reads_the_persisted_value(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.git", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("git-save").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("git-prefix", cx);
        w.press("ctrl-a", cx);
        w.input(" native ", cx);
        w.click("git-save", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        crate::backend::test_services(cx)
            .ui_preferences::<serde_json::Value>("git")
            .unwrap()
            .get("branchPrefix")
            .and_then(|v| v.as_str())
            == Some("native/")
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("git-reload", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("git-save").disabled() != Some(true)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("git-prefix", cx);
        assert_eq!(w.focused_input(cx).unwrap().value(cx).as_ref(), "native/");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn browser_add_remove_uses_shared_domain_validation_and_real_storage(
    cx: &mut TestAppContext,
) {
    let handle = crate::host::tests::open_with_height(cx, 1600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.browser", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("browser-enabled").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("browser-blocked-input", cx);
        w.input("EXAMPLE.com.", cx);
        assert_eq!(w.find("browser-blocked-add").disabled(), None);
        w.click("browser-blocked-add", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("browser-blocked-remove", 0usize)).is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(
            crate::backend::test_services(cx)
                .settings
                .browser_settings()
                .unwrap()
                .blocked_domains,
            vec!["example.com"]
        );
        w.click(("browser-blocked-remove", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find(("browser-blocked-remove", 0usize)).is_none()
    })
    .await;
    cx.update_window(handle, |_, _, cx| {
        assert!(crate::backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap()
            .blocked_domains
            .is_empty())
    })
    .unwrap();
}
