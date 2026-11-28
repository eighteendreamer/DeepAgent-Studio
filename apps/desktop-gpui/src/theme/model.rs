//! Native ownership of the original v2 theme and v1 sharing contracts.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};
pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Light,
    Dark,
    #[default]
    System,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Light,
    Dark,
}
impl Variant {
    pub fn key(self) -> &'static str {
        if self == Self::Dark {
            "dark"
        } else {
            "light"
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub accent: String,
    pub accent_hover: String,
    pub background: String,
    pub sidebar: String,
    pub elevated: String,
    pub foreground: String,
    pub foreground_muted: String,
    pub border: String,
    pub hover: String,
    pub selection: String,
    pub contrast: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opaque_windows: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_theme_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_added: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_removed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub source: String,
    pub variants: BTreeMap<Variant, Palette>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}
pub static PRESETS: LazyLock<Vec<Preset>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/theme-presets.json"
    )))
    .expect("compiled original catalog")
});
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundImage {
    pub data_url: std::sync::Arc<str>,
    pub name: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub ui_font: String,
    pub code_font: String,
    pub translucent_sidebar: bool,
    pub background_image: Option<BackgroundImage>,
    pub background_strength: f32,
    pub pointer_cursor: bool,
    pub reduce_motion: super::options::Motion,
    pub diff_markers: super::options::DiffMarkers,
    pub ui_font_size: u8,
    pub code_font_size: u8,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            ui_font: "system".into(),
            code_font: "system".into(),
            translucent_sidebar: true,
            background_image: None,
            background_strength: 15.,
            pointer_cursor: false,
            reduce_motion: super::options::Motion::System,
            diff_markers: super::options::DiffMarkers::Color,
            ui_font_size: 14,
            code_font_size: 12,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeState {
    pub schema_version: u8,
    pub mode: Mode,
    pub selected_preset_ids: BTreeMap<Variant, String>,
    pub working_palettes: BTreeMap<Variant, Palette>,
    pub preferences: Preferences,
    pub custom_presets: Vec<Preset>,
    pub revision: u64,
}
impl Default for ThemeState {
    fn default() -> Self {
        Self {
            schema_version: 2,
            mode: Mode::System,
            selected_preset_ids: BTreeMap::from([
                (Variant::Light, "codex".into()),
                (Variant::Dark, "codex".into()),
            ]),
            working_palettes: PRESETS
                .iter()
                .find(|p| p.id == "codex")
                .unwrap()
                .variants
                .clone(),
            preferences: Preferences::default(),
            custom_presets: Vec::new(),
            revision: 0,
        }
    }
}
impl ThemeState {
    pub fn variant(&self, system_dark: bool) -> Variant {
        if self.mode == Mode::Dark || self.mode == Mode::System && system_dark {
            Variant::Dark
        } else {
            Variant::Light
        }
    }
    pub fn palette(&self, v: Variant) -> &Palette {
        self.working_palettes.get(&v).expect("validated variant")
    }
    pub fn presets(&self) -> impl Iterator<Item = &Preset> {
        PRESETS.iter().chain(self.custom_presets.iter())
    }
    pub fn select(&mut self, v: Variant, id: &str) -> Result<()> {
        let p = self
            .presets()
            .find(|p| p.id == id)
            .and_then(|p| p.variants.get(&v))
            .cloned()
            .ok_or("方案不支持当前明暗模式")?;
        self.selected_preset_ids.insert(v, id.into());
        self.working_palettes.insert(v, p);
        Ok(())
    }
    pub fn edit(&mut self, v: Variant, edit: impl FnOnce(&mut Palette)) {
        edit(self.working_palettes.get_mut(&v).unwrap());
        let same = self
            .presets()
            .find(|p| Some(&p.id) == self.selected_preset_ids.get(&v))
            .and_then(|p| p.variants.get(&v))
            .is_some_and(|p| p == self.palette(v));
        if !same {
            self.selected_preset_ids
                .insert(v, format!("custom-{}", v.key()));
        }
    }
    pub fn save_preset(&mut self, v: Variant, name: &str) -> Result<String> {
        self.validate_preset_name(name)?;
        let palette = self.effective_palette(v);
        let id = format!("custom-{}-{}", v.key(), deepagent_core::id::EventId::new());
        let now = jiff::Timestamp::now().to_string();
        self.custom_presets.push(Preset {
            id: id.clone(),
            name: name.trim().into(),
            source: "custom".into(),
            variants: BTreeMap::from([(v, palette.clone())]),
            created_at: Some(now.clone()),
            updated_at: Some(now),
        });
        self.selected_preset_ids.insert(v, id.clone());
        self.working_palettes.insert(v, palette);
        Ok(id)
    }
    pub fn validate_preset_name(&self, name: &str) -> Result<()> {
        validate_name(name.trim())?;
        let normalized = name.trim().to_lowercase();
        if self.presets().any(|p| p.name.to_lowercase() == normalized) {
            return Err("已存在同名方案，请使用其他名称".into());
        }
        Ok(())
    }
    /// A scheme carries resolved variant values, independent of later global preference edits.
    pub fn effective_palette(&self, v: Variant) -> Palette {
        let mut palette = self.palette(v).clone();
        palette
            .ui_font
            .get_or_insert_with(|| self.preferences.ui_font.clone());
        palette
            .code_font
            .get_or_insert_with(|| self.preferences.code_font.clone());
        palette
            .opaque_windows
            .get_or_insert(!self.preferences.translucent_sidebar);
        palette
    }
    /// Same ownership rule as useTheme.ts: an explicit palette override stays
    /// in that variant, otherwise the shared font preference is updated.
    pub fn set_font(&mut self, v: Variant, code: bool, font: String) {
        let palette = self.palette(v);
        let overridden = if code {
            palette.code_font.is_some()
        } else {
            palette.ui_font.is_some()
        };
        if overridden {
            self.edit(v, |p| {
                if code {
                    p.code_font = Some(font)
                } else {
                    p.ui_font = Some(font)
                }
            });
        } else if code {
            self.preferences.code_font = font;
        } else {
            self.preferences.ui_font = font;
        }
    }
    pub fn set_translucent(&mut self, v: Variant, on: bool) {
        if self.palette(v).opaque_windows.is_some() {
            self.edit(v, |p| p.opaque_windows = Some(!on));
        } else {
            self.preferences.translucent_sidebar = on;
        }
    }
    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        validate_name(name)?;
        let p = self
            .custom_presets
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or("自定义方案不存在")?;
        p.name = name.trim().into();
        p.updated_at = Some(jiff::Timestamp::now().to_string());
        Ok(())
    }
    pub fn remove(&mut self, id: &str) -> Result<()> {
        if !self.custom_presets.iter().any(|p| p.id == id) {
            return Err("只能删除自定义方案".into());
        }
        self.custom_presets.retain(|p| p.id != id);
        for v in [Variant::Light, Variant::Dark] {
            if self.selected_preset_ids.get(&v).is_some_and(|s| s == id) {
                self.select(v, "codex")?;
            }
        }
        Ok(())
    }
    pub fn share(&self, v: Variant) -> String {
        let name = self
            .presets()
            .find(|p| Some(&p.id) == self.selected_preset_ids.get(&v))
            .map(|p| p.name.as_str())
            .unwrap_or(if v == Variant::Dark {
                "Dark Theme"
            } else {
                "Light Theme"
            });
        let value = serde_json::json!({"schemaVersion":1,"name":name,"variant":v,"palette":self.effective_palette(v)});
        format!(
            "deepagent-theme:v1:{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&value).unwrap())
        )
    }
    pub fn import(&mut self, value: &str) -> Result<Variant> {
        let value = value.trim();
        if value.len() > 8192 {
            return Err("分享字符串过长".into());
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(
                value
                    .strip_prefix("deepagent-theme:v1:")
                    .ok_or("不是 DeepAgent 主题分享字符串")?
                    .trim_end_matches('='),
            )
            .map_err(|_| "分享编码无效")?;
        let payload: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| "分享 JSON 无效")?;
        if payload["schemaVersion"] != 1 {
            return Err("分享版本无效".into());
        }
        let variant: Variant =
            serde_json::from_value(payload["variant"].clone()).map_err(|_| "明暗模式无效")?;
        let name = payload["name"].as_str().ok_or("方案名称无效")?.trim();
        let mut units = 0;
        let name = name
            .chars()
            .take_while(|c| {
                units += c.len_utf16();
                units <= 60
            })
            .collect::<String>();
        validate_name(&name)?;
        let mut raw = payload["palette"].clone();
        // Optional values follow the original decoder: ignore invalid semantic colors,
        // normalize fonts, and restrict code theme identifiers to the old catalog.
        let object = raw.as_object_mut().ok_or("主题颜色无效")?;
        for key in ["diffAdded", "diffRemoved", "skill"] {
            if object
                .get(key)
                .is_some_and(|v| v.as_str().and_then(hex).is_none())
            {
                object.remove(key);
            }
        }
        if object.get("opaqueWindows").is_some_and(|v| !v.is_boolean()) {
            object.remove("opaqueWindows");
        }
        if object
            .get("codeThemeId")
            .is_some_and(|v| !matches!(v.as_str(), Some("codex" | "vercel")))
        {
            object.remove("codeThemeId");
        }
        for (key, code) in [("uiFont", false), ("codeFont", true)] {
            if let Some(v) = object.get(key).cloned() {
                if let Some(v) = v.as_str() {
                    object.insert(
                        key.into(),
                        serde_json::Value::String(super::fonts::normalize(v, code)),
                    );
                } else {
                    object.remove(key);
                }
            }
        }
        let mut palette: Palette = serde_json::from_value(raw).map_err(|_| "主题颜色无效")?;
        palette.validate()?;
        palette.contrast = palette.contrast.round();
        for color in [
            &mut palette.accent,
            &mut palette.accent_hover,
            &mut palette.background,
            &mut palette.sidebar,
            &mut palette.elevated,
            &mut palette.foreground,
            &mut palette.foreground_muted,
            &mut palette.border,
            &mut palette.hover,
            &mut palette.selection,
        ]
        .into_iter()
        .chain(
            [
                &mut palette.diff_added,
                &mut palette.diff_removed,
                &mut palette.skill,
            ]
            .into_iter()
            .filter_map(Option::as_mut),
        ) {
            *color = color.to_uppercase();
        }
        let mut unique = name.clone();
        let mut n = 2;
        while self
            .custom_presets
            .iter()
            .any(|p| p.name.to_lowercase() == unique.to_lowercase())
        {
            let suffix = format!(" {n}");
            let mut units = 0;
            let prefix: String = name
                .chars()
                .take_while(|c| {
                    units += c.len_utf16();
                    units + suffix.len() <= 60
                })
                .collect();
            unique = format!("{prefix}{suffix}");
            n += 1;
        }
        let now = jiff::Timestamp::now().to_string();
        self.custom_presets.push(Preset {
            id: format!(
                "custom-{}-{}",
                variant.key(),
                deepagent_core::id::EventId::new()
            ),
            name: unique,
            source: "imported".into(),
            variants: BTreeMap::from([(variant, palette)]),
            created_at: Some(now.clone()),
            updated_at: Some(now),
        });
        Ok(variant)
    }
    /// UI confirmation composes the existing decoder and selector in one controller write.
    pub fn import_and_apply(&mut self, value: &str) -> Result<()> {
        let variant = self.import(value)?;
        let id = self
            .custom_presets
            .last()
            .expect("import appended a validated preset")
            .id
            .clone();
        self.select(variant, &id)?;
        self.mode = match variant {
            Variant::Light => Mode::Light,
            Variant::Dark => Mode::Dark,
        };
        Ok(())
    }
    #[cfg(test)]
    pub fn validate(&self) -> Result<()> {
        self.validate_fields()?;
        if let Some(image) = &self.preferences.background_image {
            super::wallpaper::decode(image)?;
        }
        Ok(())
    }
    /// The image decoder/cache validates pixels when an image changes, not on every slider save.
    pub(super) fn validate_fields(&self) -> Result<()> {
        if self.schema_version != 2 {
            return Err("主题版本无效".into());
        }
        for v in [Variant::Light, Variant::Dark] {
            self.working_palettes
                .get(&v)
                .ok_or("主题缺少明暗方案")?
                .validate()?;
            if !self.selected_preset_ids.contains_key(&v) {
                return Err("主题缺少选择状态".into());
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for p in &self.custom_presets {
            if !p.id.starts_with("custom-") || !ids.insert(&p.id) || p.variants.is_empty() {
                return Err("自定义方案标识无效或重复".into());
            }
            if p.name.trim().is_empty()
                || p.name
                    .chars()
                    .any(|c| c == '<' || c == '>' || c.is_control())
            {
                return Err("方案名称无效".into());
            }
            for palette in p.variants.values() {
                palette.validate()?;
            }
        }
        for (font, code) in [
            (&self.preferences.ui_font, false),
            (&self.preferences.code_font, true),
        ] {
            if &super::fonts::normalize(font, code) != font {
                return Err("字体选项无效".into());
            }
        }
        if !self.preferences.background_strength.is_finite()
            || !(0. ..=100.).contains(&self.preferences.background_strength)
        {
            return Err("背景强度必须在 0–100 之间".into());
        }
        if !(10..=24).contains(&self.preferences.ui_font_size)
            || !(10..=24).contains(&self.preferences.code_font_size)
        {
            return Err("字号必须在 10–24 px 之间".into());
        }
        Ok(())
    }
}
impl Palette {
    pub fn validate(&self) -> Result<()> {
        for color in [
            &self.accent,
            &self.accent_hover,
            &self.background,
            &self.sidebar,
            &self.elevated,
            &self.foreground,
            &self.foreground_muted,
            &self.border,
            &self.hover,
            &self.selection,
        ] {
            if hex(color).is_none() {
                return Err("颜色必须是有效的十六进制值".into());
            }
        }
        for color in [&self.diff_added, &self.diff_removed, &self.skill]
            .into_iter()
            .flatten()
        {
            if hex(color).is_none() {
                return Err("语义颜色无效".into());
            }
        }
        for (font, code) in [(&self.ui_font, false), (&self.code_font, true)] {
            if font
                .as_ref()
                .is_some_and(|f| super::fonts::normalize(f, code) != *f)
            {
                return Err("字体选项无效".into());
            }
        }
        if !self.contrast.is_finite() || !(0. ..=100.).contains(&self.contrast) {
            return Err("对比度必须在 0–100 之间".into());
        }
        Ok(())
    }
}
fn validate_name(value: &str) -> Result<()> {
    if value.trim().is_empty()
        || value.encode_utf16().count() > 60
        || value
            .chars()
            .any(|c| c == '<' || c == '>' || c.is_control())
    {
        Err("方案名称不能为空，最多 60 字符，不能包含控制字符或尖括号".into())
    } else {
        Ok(())
    }
}
pub fn hex(value: &str) -> Option<[f64; 3]> {
    let value = value.trim().strip_prefix('#')?;
    let expanded = if value.len() == 3 {
        value.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        value.into()
    };
    if !matches!(expanded.len(), 6 | 8) || !expanded.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(std::array::from_fn(|i| {
        u8::from_str_radix(&expanded[i * 2..i * 2 + 2], 16).unwrap() as f64
    }))
}
pub fn format(rgb: [f64; 3]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        rgb[0].round().clamp(0., 255.) as u8,
        rgb[1].round().clamp(0., 255.) as u8,
        rgb[2].round().clamp(0., 255.) as u8
    )
}
pub fn mix(a: &str, b: &str, t: f64) -> String {
    let a = hex(a).unwrap();
    let b = hex(b).unwrap();
    format(std::array::from_fn(|i| {
        a[i] + (b[i] - a[i]) * t.clamp(0., 1.)
    }))
}
pub fn luminance(rgb: [f64; 3]) -> f64 {
    let s = rgb.map(|c| {
        let c = c / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    s[0] * 0.2126 + s[1] * 0.7152 + s[2] * 0.0722
}
pub fn contrast(a: &str, b: &str) -> f64 {
    let a = luminance(hex(a).unwrap());
    let b = luminance(hex(b).unwrap());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
pub fn blend(base: &str, p: &Palette, fg: f64, bg: f64) -> String {
    let delta = (p.contrast as f64 - 50.) / 50.;
    if delta > 0. {
        mix(base, &p.foreground, delta * fg)
    } else {
        mix(base, &p.background, -delta * bg)
    }
}
