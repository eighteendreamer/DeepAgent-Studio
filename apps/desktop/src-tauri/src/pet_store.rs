//! Desktop-only pet assets and preferences, beneath the existing user data root.
//! The shipped catalog contains relative paths; no runtime dependency on reference sources.
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

#[path = "pet_packs.rs"]
mod packs;

pub const MIN_SIZE: u32 = 280;
pub const MAX_SIZE: u32 = 800;

pub const CATALOG_JSON: &str = include_str!("../resources/pets/dsh-pet/catalog.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub version: u32,
    pub pack_id: String,
    pub resource_version: String,
    pub characters: Vec<Character>,
    pub files: Vec<AssetFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub id: String,
    pub name: String,
    pub thumbnail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    pub preview: Option<String>,
    pub canvas: Dimensions,
    pub hit_box: Rect,
    pub default_size: u32,
    pub actions: BTreeMap<String, Action>,
    pub states: BTreeMap<String, ActionState>,
    pub groups: Vec<ActionGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub file: String,
    pub preview: Option<String>,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movement: Option<Movement>,
}

/// Movement belongs to an animation, never to the current model or its name.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Movement {
    pub lead_ms: u32,
    pub tail_ms: u32,
    pub min_distance: f64,
    pub max_distance: f64,
}

impl Default for Movement {
    fn default() -> Self {
        Self {
            lead_ms: 1_750,
            tail_ms: 4_800,
            min_distance: 72.0,
            max_distance: 200.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionState {
    pub actions: Vec<String>,
    pub r#loop: bool,
    pub fallback: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionGroup {
    pub id: String,
    pub actions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub version: u32,
    pub enabled: bool,
    pub sleeping: bool,
    pub character_id: String,
    pub size: u32,
    pub always_on_top: bool,
    pub follow_work: bool,
    pub bubbles: bool,
    pub position: Option<Position>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: false,
            sleeping: false,
            character_id: packs::DEFAULT_ID.into(),
            size: 462,
            always_on_top: true,
            follow_work: true,
            bubbles: true,
            position: None,
        }
    }
}

impl Preferences {
    pub fn awake(&self) -> bool {
        self.enabled && !self.sleeping
    }

    pub fn validate(&self, catalog: &Catalog) -> Result<(), String> {
        if self.version != 1 || !(MIN_SIZE..=MAX_SIZE).contains(&self.size) {
            return Err(format!(
                "桌宠配置版本或尺寸无效（允许 {MIN_SIZE}–{MAX_SIZE}）"
            ));
        }
        if !catalog
            .characters
            .iter()
            .any(|pet| pet.id == self.character_id)
        {
            return Err("桌宠角色不存在".into());
        }
        Ok(())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreferencesPatch {
    pub enabled: Option<bool>,
    pub sleeping: Option<bool>,
    pub character_id: Option<String>,
    pub size: Option<u32>,
    pub always_on_top: Option<bool>,
    pub follow_work: Option<bool>,
    pub bubbles: Option<bool>,
}

impl PreferencesPatch {
    pub fn apply(self, current: &Preferences) -> Preferences {
        let mut next = current.clone();
        if let Some(value) = self.enabled {
            next.enabled = value;
            if value {
                next.sleeping = false;
            }
        }
        if let Some(value) = self.sleeping {
            next.sleeping = value;
        }
        if let Some(value) = self.character_id {
            next.character_id = value;
        }
        if let Some(value) = self.size {
            next.size = value;
        }
        if let Some(value) = self.always_on_top {
            next.always_on_top = value;
        }
        if let Some(value) = self.follow_work {
            next.follow_work = value;
        }
        if let Some(value) = self.bubbles {
            next.bubbles = value;
        }
        next
    }
}

pub struct PetStore {
    pub root: PathBuf,
    pub source: PathBuf,
    pub catalog: Catalog,
    preferences: Option<Preferences>,
    custom_loaded: bool,
}

impl PetStore {
    pub fn new(root: PathBuf, source: PathBuf) -> Self {
        Self {
            root,
            source,
            catalog: serde_json::from_str(CATALOG_JSON).expect("validated bundled pet catalog"),
            preferences: None,
            custom_loaded: false,
        }
    }

    #[cfg(test)]
    fn resource_root(&self) -> PathBuf {
        self.root
            .join(&self.catalog.pack_id)
            .join(&self.catalog.resource_version)
    }

    fn load_custom(&mut self) -> Result<(), String> {
        if self.custom_loaded {
            return Ok(());
        }
        let directory = managed_path(&self.root, "custom")?;
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => Some(entries),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("读取自定义桌宠目录失败：{error}")),
        };
        let mut characters = Vec::new();
        for entry in entries.into_iter().flatten() {
            let entry = entry.map_err(|error| error.to_string())?;
            let id = entry.file_name();
            let Some(id) = id.to_str().filter(|id| valid_custom_id(id)) else {
                continue;
            };
            match read_custom_character(&self.root, &format!("custom/{id}"), id) {
                Ok(character) => characters.push(character),
                Err(error) => eprintln!("pet_custom_pack_invalid id={id}: {error}"),
            }
        }
        characters.sort_by(|a, b| a.id.cmp(&b.id));
        self.catalog.characters.extend(characters);
        self.custom_loaded = true;
        Ok(())
    }

    pub fn snapshot_assets(&self) -> Catalog {
        let mut catalog = self.catalog.clone();
        for character in &mut catalog.characters {
            if character.id == packs::DEFAULT_ID && !self.pack_ready(&character.id) {
                character.actions.retain(|_, action| {
                    action.preview = action
                        .preview
                        .take()
                        .filter(|path| packs::bundled_media(path));
                    packs::bundled_media(&action.file)
                });
                for group in &mut character.groups {
                    group
                        .actions
                        .retain(|name| character.actions.contains_key(name));
                }
            }
            let prefix = if valid_custom_id(&character.id) {
                format!("custom/{}", character.id)
            } else {
                format!("{}/{}", catalog.pack_id, catalog.resource_version)
            };
            character.thumbnail = format!("{prefix}/{}", character.thumbnail);
            for poster in character.poster.iter_mut() {
                *poster = format!("{prefix}/{poster}");
            }
            for preview in character.preview.iter_mut() {
                *preview = format!("{prefix}/{preview}");
            }
            for action in character.actions.values_mut() {
                action.file = format!("{prefix}/{}", action.file);
                for preview in action.preview.iter_mut() {
                    *preview = format!("{prefix}/{preview}");
                }
            }
        }
        catalog
    }

    pub fn discard_preview(&self, id: &str) -> Result<(), String> {
        if !valid_custom_id(id) {
            return Err("桌宠制作编号无效".into());
        }
        let relative = format!("staging/{id}");
        let stage = managed_path(&self.root, &relative)?;
        if !stage.exists() {
            return Ok(());
        }
        for asset in [
            "character.json",
            "poster.png",
            "idle.webm",
            "run.webm",
            "nap.webm",
        ] {
            let path = managed_path(&self.root, &format!("{relative}/{asset}"))?;
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("清理预览素材失败：{e}"))
                }
                _ => {}
            }
        }
        std::fs::remove_dir(stage).map_err(|e| format!("清理预览目录失败：{e}"))
    }

    pub fn install_custom(&mut self, id: &str) -> Result<Character, String> {
        self.load_custom()?;
        if !valid_custom_id(id) {
            return Err("桌宠制作编号无效".into());
        }
        let installed = managed_path(&self.root, &format!("custom/{id}"))?;
        if self
            .catalog
            .characters
            .iter()
            .any(|character| character.id == id)
        {
            return Err("这个桌宠已经安装".into());
        }
        let stage_relative = format!("staging/{id}");
        let stage = managed_path(&self.root, &stage_relative)?;
        let character = read_custom_character(&self.root, &stage_relative, id)?;
        ensure_directory(installed.parent().ok_or("桌宠安装目录无效")?)?;
        if installed.exists() {
            return Err("桌宠安装目录已存在".into());
        }
        std::fs::rename(stage, installed).map_err(|error| format!("安装桌宠失败：{error}"))?;
        self.catalog.characters.push(character.clone());
        Ok(character)
    }

    pub fn preferences(&mut self) -> Result<Preferences, String> {
        if let Some(preferences) = &self.preferences {
            return Ok(preferences.clone());
        }
        self.load_custom()?;
        let file = managed_path(&self.root, "settings.json")?;
        let mut preferences = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice::<Preferences>(&bytes)
                .map_err(|error| format!("读取桌宠配置失败（{}）：{error}", file.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
            Err(error) => return Err(format!("读取桌宠配置失败：{error}")),
        };
        if (valid_custom_id(&preferences.character_id)
            && !self
                .catalog
                .characters
                .iter()
                .any(|c| c.id == preferences.character_id))
            || !self.character_ready(&preferences.character_id)
        {
            eprintln!(
                "pet_selected_pack_unavailable: {}",
                preferences.character_id
            );
            preferences.character_id = Preferences::default().character_id;
        }
        preferences.validate(&self.catalog)?;
        self.preferences = Some(preferences.clone());
        Ok(preferences)
    }

    pub fn save(&mut self, preferences: Preferences) -> Result<(), String> {
        preferences.validate(&self.catalog)?;
        if !self.character_ready(&preferences.character_id) {
            return Err("请先下载所选桌宠".into());
        }
        ensure_directory(&self.root)?;
        let file = managed_path(&self.root, "settings.json")?;
        atomic_write(
            &file,
            &serde_json::to_vec_pretty(&preferences).map_err(|e| e.to_string())?,
        )?;
        self.preferences = Some(preferences);
        Ok(())
    }

    pub fn assets(&self) -> PetAssets {
        PetAssets {
            root: self.root.clone(),
            source: self.source.clone(),
            relative: format!("{}/{}", self.catalog.pack_id, self.catalog.resource_version),
            files: self
                .catalog
                .files
                .iter()
                .filter(|file| packs::bundled_asset(file))
                .cloned()
                .collect(),
            installed: Default::default(),
        }
    }
}

// Keep bundled file I/O independent of the mutable catalog and preferences.
pub struct PetAssets {
    root: PathBuf,
    source: PathBuf,
    relative: String,
    files: Vec<AssetFile>,
    installed: std::sync::Mutex<bool>,
}

impl PetAssets {
    pub fn ready(&self) -> bool {
        self.installed.try_lock().is_ok_and(|ready| *ready)
    }

    pub fn install(&self) -> Result<(), String> {
        let mut installed = self.installed.lock().map_err(|e| e.to_string())?;
        if *installed {
            return Ok(());
        }
        ensure_directory(&self.root)?;
        let destination = managed_path(&self.root, &self.relative)?;
        ensure_directory(&destination)?;
        for asset in &self.files {
            let source = managed_path(&self.source, &asset.path)?;
            let target = managed_path(&destination, &asset.path)?;
            let metadata = std::fs::metadata(&source)
                .map_err(|error| format!("桌宠内置资源缺失（{}）：{error}", source.display()))?;
            if !metadata.is_file() || metadata.len() != asset.bytes {
                return Err(format!("桌宠内置资源大小不匹配：{}", asset.path));
            }
            if std::fs::metadata(&target).is_ok_and(|metadata| metadata.len() == asset.bytes) {
                continue;
            }
            if let Some(parent) = target.parent() {
                ensure_directory(parent)?;
            }
            let bytes = std::fs::read(&source).map_err(|error| error.to_string())?;
            atomic_write(&target, &bytes)?;
        }
        atomic_write(&destination.join("catalog.json"), CATALOG_JSON.as_bytes())?;
        *installed = true;
        Ok(())
    }
}

pub const CUSTOM_WIDTH: u32 = 640;
pub const CUSTOM_HEIGHT: u32 = 360;
pub const RUN_ACTION: &str = "原地左转奔跑";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CustomManifest {
    pub version: u32,
    pub name: String,
    pub hit_box: Rect,
    #[serde(default)]
    pub nap: bool,
}

impl CustomManifest {
    pub fn validate_name(name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control)
        {
            return Err("请输入 1–64 字的桌宠名称".into());
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        Self::validate_name(&self.name)?;
        let r = self.hit_box;
        if self.version != 1
            || !(r.x >= 0.0
                && r.y >= 0.0
                && r.width >= 2.0
                && r.height >= 2.0
                && r.x + r.width <= f64::from(CUSTOM_WIDTH)
                && r.y + r.height <= f64::from(CUSTOM_HEIGHT))
        {
            return Err("桌宠角色包版本或活动区域无效".into());
        }
        Ok(())
    }
}

fn valid_custom_id(id: &str) -> bool {
    id.strip_prefix("pet-").is_some_and(|suffix| {
        (6..=40).contains(&suffix.len()) && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
    })
}

fn read_custom_character(root: &Path, dir: &str, id: &str) -> Result<Character, String> {
    let file = managed_path(root, &format!("{dir}/character.json"))?;
    let mut file = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    use std::io::Read;
    (&mut file)
        .take(1025)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let manifest: CustomManifest = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    manifest.validate()?;
    let assets = [
        ("poster.png", b"\x89PNG\r\n\x1a\n".as_slice()),
        ("idle.webm", b"\x1a\x45\xdf\xa3".as_slice()),
        ("run.webm", b"\x1a\x45\xdf\xa3".as_slice()),
    ];
    let nap = manifest
        .nap
        .then_some(("nap.webm", b"\x1a\x45\xdf\xa3".as_slice()));
    for (asset, signature) in assets.into_iter().chain(nap) {
        let path = managed_path(root, &format!("{dir}/{asset}"))?;
        let metadata = path
            .metadata()
            .map_err(|e| format!("桌宠素材 {asset}：{e}"))?;
        if !metadata.is_file() || metadata.len() > 32 * 1024 * 1024 {
            return Err(format!("桌宠素材 {asset} 无效"));
        }
        let mut header = [0; 8];
        std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut header[..signature.len()]))
            .map_err(|e| format!("读取桌宠素材 {asset} 失败：{e}"))?;
        if !header.starts_with(signature) {
            return Err(format!("桌宠素材 {asset} 格式无效"));
        }
    }
    let action = |file: &str| Action {
        file: file.into(),
        preview: None,
        width: CUSTOM_WIDTH,
        height: CUSTOM_HEIGHT,
        movement: (file == "run.webm").then_some(Movement {
            lead_ms: 0,
            tail_ms: 0,
            ..Movement::default()
        }),
    };
    let mut actions = BTreeMap::from([
        ("idle".into(), action("idle.webm")),
        (RUN_ACTION.into(), action("run.webm")),
    ]);
    if manifest.nap {
        actions.insert("原地小憩沉眠".into(), action("nap.webm"));
    }
    Ok(Character {
        id: id.into(),
        name: manifest.name,
        thumbnail: "poster.png".into(),
        poster: Some("poster.png".into()),
        preview: None,
        canvas: Dimensions {
            width: CUSTOM_WIDTH,
            height: CUSTOM_HEIGHT,
        },
        hit_box: manifest.hit_box,
        default_size: Preferences::default().size,
        actions,
        states: BTreeMap::from([(
            "idle".into(),
            ActionState {
                actions: vec!["idle".into()],
                r#loop: true,
                fallback: None,
            },
        )]),
        groups: vec![
            ActionGroup {
                id: "move".into(),
                actions: vec![RUN_ACTION.into()],
                weight: Some(5),
            },
            ActionGroup {
                id: "小动作".into(),
                actions: if manifest.nap {
                    vec!["原地小憩沉眠".into()]
                } else {
                    vec![]
                },
                weight: Some(2),
            },
        ],
    })
}

fn ensure_directory(directory: &Path) -> Result<(), String> {
    reject_link(directory)?;
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("创建桌宠资源目录失败（{}）：{error}", directory.display()))
}

fn reject_link(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            #[cfg(windows)]
            let reparse_point = {
                use std::os::windows::fs::MetadataExt;
                metadata.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let reparse_point = false;
            if metadata.file_type().is_symlink() || reparse_point {
                return Err(format!(
                    "桌宠资源路径不允许链接或联接点：{}",
                    path.display()
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("检查桌宠资源路径失败：{error}")),
    }
}

pub fn managed_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if relative.is_empty()
        || relative.contains(['\\', ':'])
        || !Path::new(relative)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("桌宠资源必须使用目录内的相对路径".into());
    }
    reject_link(root)?;
    let mut path = root.to_path_buf();
    for part in Path::new(relative).components() {
        path.push(part);
        reject_link(&path)?;
    }
    Ok(path)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    reject_link(path)?;
    let parent = path.parent().ok_or("桌宠资源没有父目录")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temporary.write_all(bytes).map_err(|e| e.to_string())?;
    temporary.as_file().sync_all().map_err(|e| e.to_string())?;
    temporary
        .persist(path)
        .map_err(|e| format!("保存桌宠资源失败：{e}"))?;
    Ok(())
}

/// Keep the whole transparent canvas visible, including on negative-coordinate monitors.
pub fn clamp_position(position: Position, width: f64, height: f64, areas: &[Rect]) -> Position {
    let Some(area) = areas.iter().min_by(|a, b| {
        let distance = |area: &Rect| {
            let x = f64::from(position.x).clamp(area.x, area.x + area.width);
            let y = f64::from(position.y).clamp(area.y, area.y + area.height);
            (x - f64::from(position.x)).powi(2) + (y - f64::from(position.y)).powi(2)
        };
        distance(a).total_cmp(&distance(b))
    }) else {
        return position;
    };
    Position {
        x: f64::from(position.x).clamp(area.x, area.x + (area.width - width).max(0.0)) as i32,
        y: f64::from(position.y).clamp(area.y, area.y + (area.height - height).max(0.0)) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_posters_resolve_in_the_same_pack_as_their_animations() {
        let store = PetStore::new(PathBuf::new(), PathBuf::new());
        let snapshot = store.snapshot_assets();
        for character in &snapshot.characters {
            let poster = character
                .poster
                .as_ref()
                .expect("bundled front-frame poster");
            assert!(poster.starts_with("dsh-pet/1/"));
            assert_ne!(poster, &character.thumbnail);
        }
        // Older catalogs do not require this optional presentation field.
        let mut legacy = serde_json::to_value(&store.catalog.characters[0]).unwrap();
        legacy.as_object_mut().unwrap().remove("poster");
        assert!(serde_json::from_value::<Character>(legacy)
            .unwrap()
            .poster
            .is_none());
    }

    #[test]
    fn resources_install_to_the_user_root_and_repair_missing_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".deepagent/files/pets");
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/pets/dsh-pet");
        let store = PetStore::new(root.clone(), source);
        let assets = store.assets();
        assert!(!assets.ready());
        assets.install().unwrap();
        assert!(assets.ready());
        let installed = store.resource_root();
        assert!(installed.starts_with(root));
        assert!(installed.join("catalog.json").is_file());
        assert!(installed.join("character.png").is_file());
        assert!(!installed.join("ai-pet-7in1/gpt/webm").exists());
        let missing = store.missing_packs();
        assert_eq!(missing.len(), 7);
        assert!(missing.iter().any(|id| id == packs::DEFAULT_ID));
        assert_eq!(store.snapshot_assets().characters[0].actions.len(), 3);
        for id in missing.into_iter().filter(|id| id != packs::DEFAULT_ID) {
            let dir = installed.join("ai-pet-7in1").join(id);
            assert!(dir.join("cover.png").is_file());
            assert_eq!(std::fs::read_dir(dir).unwrap().count(), 1);
        }
        for asset in &assets.files {
            assert_eq!(
                std::fs::metadata(installed.join(&asset.path))
                    .unwrap()
                    .len(),
                asset.bytes
            );
        }
        let animation = installed.join("webm/待机呼吸休闲.webm");
        std::fs::write(&animation, b"truncated").unwrap();
        store.assets().install().unwrap();
        assert!(std::fs::metadata(animation).unwrap().len() > 1000);
    }

    #[test]
    fn preferences_round_trip_without_losing_position_when_controls_change() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = PetStore::new(temp.path().to_path_buf(), PathBuf::new());
        let mut original = store.preferences().unwrap();
        original.position = Some(Position { x: -640, y: 200 });
        store.save(original.clone()).unwrap();
        let changed = PreferencesPatch {
            size: Some(600),
            ..Default::default()
        }
        .apply(&original);
        store.save(changed).unwrap();
        store.preferences = None;
        let loaded = store.preferences().unwrap();
        assert_eq!(loaded.size, 600);
        assert_eq!(loaded.position, original.position);
        assert!(!loaded.enabled);
    }

    #[test]
    fn custom_pack_v1_and_existing_preferences_survive_the_new_catalog() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("custom/pet-compat01");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("character.json"),
            br#"{"version":1,"name":"Created pet","hitBox":{"x":200,"y":50,"width":240,"height":285},"nap":true}"#).unwrap();
        std::fs::write(directory.join("poster.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        for name in ["idle.webm", "run.webm", "nap.webm"] {
            std::fs::write(directory.join(name), b"\x1a\x45\xdf\xa3payload").unwrap();
        }
        let preferences = Preferences {
            enabled: true,
            sleeping: true,
            character_id: "pet-compat01".into(),
            size: 600,
            always_on_top: false,
            follow_work: false,
            bubbles: false,
            position: Some(Position { x: -840, y: 400 }),
            ..Preferences::default()
        };
        std::fs::write(
            temp.path().join("settings.json"),
            serde_json::to_vec(&preferences).unwrap(),
        )
        .unwrap();
        let mut store = PetStore::new(temp.path().into(), PathBuf::new());
        assert_eq!(store.preferences().unwrap(), preferences);
        let custom = store
            .catalog
            .characters
            .iter()
            .find(|c| c.id == "pet-compat01")
            .unwrap();
        assert_eq!(custom.actions[RUN_ACTION].movement.unwrap().tail_ms, 0);
        assert_eq!(custom.groups[0].actions, vec![RUN_ACTION]);
        assert!(custom.actions.contains_key("原地小憩沉眠"));
        let snapshot = store.snapshot_assets();
        let custom_snapshot = snapshot
            .characters
            .iter()
            .find(|c| c.id == "pet-compat01")
            .unwrap();
        assert_eq!(
            custom_snapshot.poster.as_deref(),
            Some("custom/pet-compat01/poster.png")
        );
        let changed = PreferencesPatch {
            character_id: Some("gpt".into()),
            ..Default::default()
        }
        .apply(&preferences);
        assert!(store.save(changed.clone()).is_err());
        // A previous version could persist a selection whose videos are now absent.
        std::fs::write(
            temp.path().join("settings.json"),
            serde_json::to_vec(&changed).unwrap(),
        )
        .unwrap();
        let mut restarted = PetStore::new(temp.path().into(), PathBuf::new());
        let restored = restarted.preferences().unwrap();
        assert_eq!(restored.character_id, "blue-maid");
        assert_eq!(restored.position, changed.position);
        assert!(restarted
            .catalog
            .characters
            .iter()
            .any(|c| c.id == "pet-compat01"));
        assert!(directory.join("run.webm").is_file());
    }

    #[test]
    fn invalid_configuration_is_reported_and_never_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("settings.json");
        std::fs::write(&file, b"broken json").unwrap();
        let mut store = PetStore::new(temp.path().to_path_buf(), PathBuf::new());
        assert!(store.preferences().is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"broken json");
        assert!(Preferences {
            size: 50,
            ..Default::default()
        }
        .validate(&store.catalog)
        .is_err());
    }

    #[test]
    fn paths_cannot_escape_the_managed_directory() {
        let temp = tempfile::tempdir().unwrap();
        for invalid in [
            "../file",
            "/file",
            "C:/file",
            "..\\file",
            "",
            "a/../../file",
        ] {
            assert!(managed_path(temp.path(), invalid).is_err(), "{invalid}");
        }
        assert_eq!(
            managed_path(temp.path(), "webm/写代码.webm").unwrap(),
            temp.path().join("webm/写代码.webm")
        );
    }

    #[test]
    fn monitor_removal_and_negative_coordinates_keep_the_pet_visible() {
        let areas = [Rect {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        }];
        assert_eq!(
            clamp_position(Position { x: -800, y: 100 }, 462.0, 388.0, &areas),
            Position { x: -800, y: 100 }
        );
        assert_eq!(
            clamp_position(Position { x: 2500, y: 2000 }, 462.0, 388.0, &areas),
            Position { x: -462, y: 652 }
        );
    }
}
