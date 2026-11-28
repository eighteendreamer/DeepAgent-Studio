//! Register the original bundled fonts under their real OpenType family names.
use gpui_kit::{App, SharedString};
use std::{collections::BTreeMap, sync::LazyLock};

static NAMES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/theme-font-names.json"
    )))
    .unwrap()
});
pub const UI: &[(&str, &str)] = &[
    ("system", "系统"),
    ("geist", "Geist"),
    ("inter", "Inter"),
    ("source-sans-3", "Source Sans 3"),
    ("carlito", "Carlito"),
    ("source-han-sans", "思源黑体 CN"),
];
pub const CODE: &[(&str, &str)] = &[
    ("system", "系统"),
    ("geist-mono", "Geist Mono"),
    ("cascadia-mono", "Cascadia Mono"),
    ("jetbrains-mono", "JetBrains Mono"),
    ("fira-code", "Fira Code"),
];
pub fn init(cx: &mut App) {
    let fonts: &[std::borrow::Cow<'static, [u8]>] =
        include!(concat!(env!("OUT_DIR"), "/theme-fonts.rs"));
    if let Err(error) = cx.text_system().add_fonts(fonts.to_vec()) {
        eprintln!("Bundled theme font registration failed: {error}");
    }
}
pub fn normalize(value: &str, code: bool) -> String {
    let value = value.trim().to_lowercase();
    let first = value
        .split(',')
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches(['\'', '"']);
    // Old default CSS stacks used Inter, but meant the system fallback.
    if value.starts_with("inter, -apple-system") {
        return "system".into();
    }
    if !code
        && matches!(
            first,
            "deepagent source han sans cn"
                | "source han sans sc"
                | "source han sans cn"
                | "思源黑体"
        )
    {
        return "source-han-sans".into();
    }
    let catalog = if code { CODE } else { UI };
    catalog
        .iter()
        .find(|(id, label)| {
            value == *id
                || first == label.to_lowercase()
                || first == format!("deepagent {}", label.to_lowercase())
                || *id == "source-han-sans"
                    && matches!(
                        first,
                        "source han sans sc" | "source han sans cn" | "思源黑体"
                    )
        })
        .map(|(id, _)| (*id).into())
        .unwrap_or_else(|| "system".into())
}
pub fn family(id: &str, code: bool) -> SharedString {
    let file = match id {
        "geist" => "Geist-Variable",
        "inter" => "InterVariable",
        "source-sans-3" => "SourceSans3-Upright",
        "carlito" => "Carlito-Regular",
        "source-han-sans" => "SourceHanSansCN",
        "geist-mono" => "GeistMono-Variable",
        "cascadia-mono" => "CascadiaMono",
        "jetbrains-mono" => "JetBrainsMono",
        "fira-code" => "FiraCode",
        _ => "",
    };
    NAMES
        .get(file)
        .cloned()
        .unwrap_or_else(|| {
            if code {
                "Consolas".into()
            } else {
                "Microsoft YaHei UI".into()
            }
        })
        .into()
}
