//! Optional videos are separate, pinned GitHub Release assets. Only the catalog
//! supplies output paths. A download never holds the preferences mutex.
use super::{ensure_directory, managed_path, AssetFile, PetStore};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
#[cfg(debug_assertions)]
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Deserialize)]
struct Index {
    tag: String,
    packs: BTreeMap<String, Pack>,
}
#[derive(Deserialize)]
struct Pack {
    bytes: u64,
    sha256: String,
}
static INDEX: LazyLock<Index> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../pet-packs.json")).expect("validated desktop pet packs")
});

pub(super) fn optional_asset(file: &AssetFile) -> bool {
    file.path
        .strip_prefix("ai-pet-7in1/")
        .is_some_and(|rest| rest.contains('/') && !rest.ends_with("/cover.png"))
}

pub(super) const DEFAULT_ID: &str = "blue-maid";
static BUNDLED_MEDIA: LazyLock<Vec<String>> = LazyLock::new(|| {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
        .expect("valid Tauri configuration");
    config["bundle"]["resources"]
        .as_array()
        .expect("Tauri resource list")
        .iter()
        .filter_map(|entry| entry.as_str()?.strip_prefix("resources/pets/dsh-pet/"))
        .filter(|path| path.starts_with("webm/") || path.starts_with("preview/"))
        .map(str::to_owned)
        .collect()
});

pub(super) fn bundled_media(path: &str) -> bool {
    BUNDLED_MEDIA.iter().any(|item| item == path)
}

/// Keep the default pet usable offline with a small idle/movement set. The
/// catalog still describes every action, and the player falls back to idle
/// when an optional animation is not installed.
pub(super) fn bundled_asset(file: &AssetFile) -> bool {
    if optional_asset(file) {
        return false;
    }
    if file.path.starts_with("webm/") || file.path.starts_with("preview/") {
        return bundled_media(&file.path);
    }
    true
}

pub(crate) struct DownloadPlan {
    root: PathBuf,
    relative: String,
    id: String,
    files: Vec<AssetFile>,
    pack: &'static Pack,
}

impl PetStore {
    fn downloadable_assets(&self, id: &str) -> impl Iterator<Item = &AssetFile> {
        let prefix = format!("ai-pet-7in1/{id}/");
        let default_pet = id == DEFAULT_ID;
        self.catalog.files.iter().filter(move |file| {
            if default_pet {
                !bundled_asset(file) && !optional_asset(file)
            } else {
                file.path.starts_with(&prefix) && optional_asset(file)
            }
        })
    }

    pub(super) fn character_ready(&self, id: &str) -> bool {
        id == DEFAULT_ID || self.pack_ready(id)
    }

    pub(super) fn pack_ready(&self, id: &str) -> bool {
        if !INDEX.packs.contains_key(id) {
            return true;
        }
        let relative = format!("{}/{}", self.catalog.pack_id, self.catalog.resource_version);
        let Ok(directory) = managed_path(&self.root, &relative) else {
            return false;
        };
        if !directory.is_dir() {
            return false;
        }
        let mut files = self.downloadable_assets(id).peekable();
        files.peek().is_some()
            && files.all(|asset| {
                managed_path(&directory, &asset.path).is_ok_and(|path| {
                    path.metadata()
                        .is_ok_and(|m| m.is_file() && m.len() == asset.bytes)
                })
            })
    }

    pub fn missing_packs(&self) -> Vec<String> {
        INDEX
            .packs
            .keys()
            .filter(|id| !self.pack_ready(id))
            .cloned()
            .collect()
    }

    pub fn download_plan(&self, id: &str) -> Result<Option<DownloadPlan>, String> {
        let pack = INDEX.packs.get(id).ok_or("不支持下载该桌宠")?;
        if self.pack_ready(id) {
            return Ok(None);
        }
        let files: Vec<_> = self.downloadable_assets(id).cloned().collect();
        if files.is_empty() {
            return Err("桌宠清单为空".into());
        }
        let mut relative = format!("{}/{}", self.catalog.pack_id, self.catalog.resource_version);
        if id != DEFAULT_ID {
            relative.push_str(&format!("/ai-pet-7in1/{id}"));
        }
        Ok(Some(DownloadPlan {
            root: self.root.clone(),
            relative,
            id: id.to_owned(),
            files,
            pack,
        }))
    }
}

impl DownloadPlan {
    fn url(&self) -> String {
        format!(
            "https://github.com/eighteendreamer/DeepAgent-Studio/releases/download/{}/{}.zip",
            INDEX.tag, self.id
        )
    }

    fn source(&self) -> Result<Box<dyn Read>, String> {
        let url = self.url();
        #[cfg(debug_assertions)]
        let url = {
            // Native acceptance can serve release artifacts over loopback. Hashes
            // and extraction are identical to production, including for local ZIPs.
            if let Some(port) = std::env::var("DEEPAGENT_PET_TEST_PORT")
                .ok()
                .and_then(|p| p.parse::<u16>().ok())
            {
                format!("http://127.0.0.1:{port}/{}/{}.zip", INDEX.tag, self.id)
            } else {
                let local = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../target/pet-packs")
                    .join(&INDEX.tag)
                    .join(format!("{}.zip", self.id));
                if local.is_file() {
                    return File::open(local)
                        .map(|f| Box::new(f) as Box<dyn Read>)
                        .map_err(|e| e.to_string());
                }
                url
            }
        };
        let response = reqwest::blocking::Client::builder()
            .https_only(url.starts_with("https://"))
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()
            .and_then(|client| client.get(url).send())
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("桌宠下载失败：{}", e.without_url()))?;
        if response
            .content_length()
            .is_some_and(|n| n != self.pack.bytes)
        {
            return Err("桌宠下载大小不匹配".into());
        }
        Ok(Box::new(response))
    }

    pub fn install(&self, progress: impl Fn(u64)) -> Result<(), String> {
        self.install_from(self.source()?, progress)
    }

    fn install_from(&self, mut source: impl Read, progress: impl Fn(u64)) -> Result<(), String> {
        let destination = managed_path(&self.root, &self.relative)?;
        let parent = destination.parent().ok_or("桌宠资源目录无效")?;
        ensure_directory(parent)?;
        let temp = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
        let mut file = tempfile::tempfile_in(temp.path()).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut total = 0;
        let mut buffer = vec![0; 128 * 1024];
        let mut last = 0;
        loop {
            let n = source
                .read(&mut buffer)
                .map_err(|e| format!("读取桌宠资源失败：{e}"))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.pack.bytes {
                return Err("桌宠包超出预期大小".into());
            }
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            let percent = total * 95 / self.pack.bytes;
            if percent > last {
                progress(percent);
                last = percent;
            }
        }
        if total != self.pack.bytes || format!("{:x}", hash.finalize()) != self.pack.sha256 {
            return Err("桌宠包完整性校验失败".into());
        }
        file.rewind().map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let stage = temp.path().join("stage");
        ensure_directory(&stage)?;
        let prefix = if self.id == DEFAULT_ID {
            String::new()
        } else {
            format!("ai-pet-7in1/{}/", self.id)
        };
        for asset in &self.files {
            let entry = archive
                .by_name(&asset.path)
                .map_err(|_| format!("桌宠包缺少 {}", asset.path))?;
            if entry.size() != asset.bytes {
                return Err("桌宠文件大小不匹配".into());
            }
            let mut bytes = Vec::new();
            entry
                .take(asset.bytes + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 != asset.bytes
                || format!("{:x}", Sha256::digest(&bytes)) != asset.sha256
            {
                return Err(format!("桌宠文件校验失败：{}", asset.path));
            }
            let relative = asset.path.strip_prefix(&prefix).ok_or("桌宠路径无效")?;
            let target = managed_path(&stage, relative)?;
            if let Some(parent) = target.parent() {
                ensure_directory(parent)?;
            }
            std::fs::write(target, bytes).map_err(|e| e.to_string())?;
        }
        // Blue Maid shares its directory with offline media and all other pets.
        // Merge only verified entries after the entire archive passes validation.
        if self.id == DEFAULT_ID {
            for asset in &self.files {
                let target = managed_path(&destination, &asset.path)?;
                ensure_directory(target.parent().ok_or("桌宠路径无效")?)?;
                std::fs::copy(stage.join(&asset.path), &target)
                    .map_err(|e| format!("桌宠安装失败（{}）：{e}", asset.path))?;
            }
            progress(100);
            return Ok(());
        }
        let backup = temp.path().join("previous");
        let repair = destination.exists();
        if repair {
            std::fs::rename(&destination, &backup).map_err(|e| e.to_string())?;
        }
        if let Err(error) = std::fs::rename(stage, &destination) {
            if repair && std::fs::rename(&backup, &destination).is_err() {
                let saved = temp.keep();
                return Err(format!(
                    "桌宠安装失败，原文件保留在 {}：{error}",
                    saved.display()
                ));
            }
            return Err(format!("桌宠安装失败：{error}"));
        }
        progress(100);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn one_click_plans_only_one_pack_and_rejects_unknown_ids() {
        let temp = tempfile::tempdir().unwrap();
        let store = PetStore::new(temp.path().into(), PathBuf::new());
        for invalid in ["pet-custom01", "../gpt", "all", ""] {
            assert!(store.download_plan(invalid).is_err());
        }
        assert_eq!(store.missing_packs().len(), 7);
        for id in store.missing_packs() {
            let plan = store.download_plan(&id).unwrap().unwrap();
            assert!(plan.url().ends_with(&format!("/pets-v1/{id}.zip")));
            let mut expected: Vec<_> = if id == "blue-maid" {
                store
                    .catalog
                    .files
                    .iter()
                    .filter(|file| !bundled_asset(file) && !optional_asset(file))
                    .map(|file| &file.path)
                    .collect()
            } else {
                let prefix = format!("ai-pet-7in1/{id}/");
                store
                    .catalog
                    .files
                    .iter()
                    .map(|file| &file.path)
                    .filter(|path| path.starts_with(&prefix) && !path.ends_with("/cover.png"))
                    .collect()
            };
            if id == "blue-maid" {
                assert_eq!(expected.len(), 219);
            } else {
                assert_eq!(expected.len(), 114);
            }
            let mut planned: Vec<_> = plan.files.iter().map(|file| &file.path).collect();
            expected.sort_unstable();
            planned.sort_unstable();
            assert_eq!(planned, expected);
        }
    }

    #[test]
    fn corrupt_download_preserves_previous_files_then_retry_installs_only_gpt() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = PetStore::new(temp.path().into(), PathBuf::new());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for asset in store
            .catalog
            .files
            .iter_mut()
            .filter(|f| f.path.starts_with("ai-pet-7in1/gpt/"))
        {
            zip.start_file(&asset.path, zip::write::FileOptions::default())
                .unwrap();
            zip.write_all(b"data").unwrap();
            asset.bytes = 4;
            asset.sha256 = format!("{:x}", Sha256::digest(b"data"));
        }
        let bytes = zip.finish().unwrap().into_inner();
        let mut plan = store.download_plan("gpt").unwrap().unwrap();
        plan.pack = Box::leak(Box::new(Pack {
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        }));
        let dir = temp.path().join(&plan.relative);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cover.png"), b"old").unwrap();
        assert!(plan.install_from(&bytes[1..], |_| {}).is_err());
        assert_eq!(std::fs::read(dir.join("cover.png")).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.parent().unwrap()).unwrap().count(), 1);
        plan.install_from(bytes.as_slice(), |_| {}).unwrap();
        assert_eq!(store.missing_packs().len(), 6);
        assert!(store.download_plan("gpt").unwrap().is_none());
        assert_eq!(std::fs::read_dir(dir.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(dir.join("webm")).unwrap().count(), 112);
    }
}
