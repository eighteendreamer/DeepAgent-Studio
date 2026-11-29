use std::sync::LazyLock;

use gpui_kit::SharedString;
use serde_json::Value;

use crate::host::actions::Repository;

static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/about-locales.json"
    )))
    .expect("build-validated about catalog")
});

#[derive(Clone)]
pub struct AboutCopy {
    pub language: String,
}

impl Default for AboutCopy {
    fn default() -> Self {
        Self::new("zh")
    }
}

impl AboutCopy {
    pub fn new(language: &str) -> Self {
        Self {
            language: if CATALOG.get(language).is_some() {
                language
            } else {
                "zh"
            }
            .into(),
        }
    }

    #[cfg(test)]
    pub fn languages() -> Vec<String> {
        CATALOG
            .as_object()
            .expect("locale map")
            .keys()
            .cloned()
            .collect()
    }

    pub fn text(&self, key: &str) -> SharedString {
        let pointer = format!("/{}", key.replace('.', "/"));
        CATALOG[&self.language]
            .pointer(&pointer)
            .and_then(Value::as_str)
            .or_else(|| CATALOG["zh"].pointer(&pointer).and_then(Value::as_str))
            .unwrap_or_else(|| panic!("missing about translation: {key}"))
            .to_owned()
            .into()
    }

    pub fn developer(&self, developer: Developer, field: &str) -> SharedString {
        self.text(&format!("developers.{}.{field}", developer.id()))
    }
}

#[derive(Clone, Copy)]
pub enum Developer {
    Eighteen,
    Designer,
}

impl Developer {
    pub const ALL: [Self; 2] = [Self::Eighteen, Self::Designer];
    pub fn id(self) -> &'static str {
        match self {
            Self::Eighteen => "eighteen",
            Self::Designer => "designer",
        }
    }
    pub fn repository(self) -> Repository {
        match self {
            Self::Eighteen => Repository::Eighteen,
            Self::Designer => Repository::Designer,
        }
    }
    pub fn avatar(self) -> String {
        format!("avatars/{}.png", self.id())
    }
    pub fn qr(self, payment: &str) -> String {
        format!("support/{}-{payment}.jpg", self.id())
    }
}
