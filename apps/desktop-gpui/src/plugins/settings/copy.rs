use gpui_kit::SharedString;
use serde_json::Value;
use std::sync::LazyLock;

static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../desktop/src/locales/zh.json"))
        .expect("existing locale is valid JSON")
});

pub fn text(key: &str) -> SharedString {
    COPY.pointer(&format!("/{}", key.replace('.', "/")))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing existing settings copy: {key}"))
        .to_owned()
        .into()
}
