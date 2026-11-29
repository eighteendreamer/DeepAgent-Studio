use gpui_kit::{assets::IconName, SharedString};
use serde_json::Value;
use std::sync::LazyLock;
static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!("../../../../desktop/src/locales/zh.json"))
        .expect("existing locale is valid")["automationView"]
        .clone()
});
pub(super) fn text(key: &str) -> SharedString {
    COPY.pointer(&format!("/{}", key.replace('.', "/")))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing original automation copy: {key}"))
        .to_owned()
        .into()
}
#[derive(Clone, Copy)]
pub(super) struct Template {
    pub id: &'static str,
    pub cron: &'static str,
    pub icon: IconName,
}
pub(super) const TEMPLATES: &[Template] = &[
    Template {
        id: "dailyBriefing",
        cron: "0 9 * * *",
        icon: IconName::Bell,
    },
    Template {
        id: "weeklyReview",
        cron: "0 9 * * 1",
        icon: IconName::CalendarCheck,
    },
    Template {
        id: "projectMonitoring",
        cron: "0 18 * * 1-5",
        icon: IconName::ChartNoAxesCombined,
    },
];
pub(super) fn next_run(time: Option<i64>) -> String {
    time.and_then(|time| jiff::Timestamp::from_millisecond(time).ok())
        .map(|time| {
            let local = time.to_zoned(jiff::tz::TimeZone::system());
            format!(
                "下次 {}月{}日 {:02}:{:02}",
                local.month(),
                local.day(),
                local.hour(),
                local.minute()
            )
        })
        .unwrap_or_else(|| text("noNextRun").to_string())
}
