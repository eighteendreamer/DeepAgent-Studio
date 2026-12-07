//! Read-only turn review extends the existing checkpoint, not the live worktree.
//! Capture after an executed mutation, before publishing its completion event.

use std::io::{Read, Write};
use std::time::Duration;

use sha2::{Digest, Sha256};
use similar::{ChangeTag, TextDiff};

use super::*;

const MAX_TEXT_BYTES: u64 = 512 * 1024;
const MAX_PATCH_BYTES: usize = 96_000;
const MAX_REVIEW_PATCHES: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointFileChange {
    pub path: String,
    pub kind: MutationKind,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
    pub revision: String,
    pub truncated: bool,
    pub unavailable_reason: Option<String>,
    pub patch_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointReviewDiff {
    pub version: u32,
    pub text: String,
    pub truncated: bool,
    pub unavailable_reason: Option<String>,
}

impl CheckpointManager {
    /// File-only undo reuses the existing prepared restore/compensation boundary.
    /// The host supplies its SDK diff verification; no transcript is rewound.
    pub fn undo_review_with<T>(
        record: &CheckpointRecord,
        mut verify: impl FnMut(&CheckpointFileChange, Option<&[u8]>, Option<&[u8]>, &str) -> Result<()>,
        finalize: impl FnOnce(Vec<PathBuf>) -> Result<T>,
    ) -> Result<T> {
        let mut manifest: CheckpointManifest = serde_json::from_str(&record.manifest)?;
        let changes = Self::review_files(record)?
            .ok_or_else(|| CoreError::invalid("该轮次没有完整变更快照"))?;
        if changes.is_empty() {
            return Err(CoreError::invalid("该轮次没有可撤销的文件修改"));
        }
        let root = normalize_path(Path::new(&record.workspace_root));
        for change in &changes {
            if change.truncated
                || change.unavailable_reason.is_some()
                || Path::new(&change.path)
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
                || change
                    .path
                    .split('/')
                    .any(|part| part.eq_ignore_ascii_case(".git"))
            {
                return Err(CoreError::invalid(
                    "快照不完整或包含不支持的路径，无法安全撤销",
                ));
            }
        }
        manifest.entries.retain(|entry| {
            changes
                .iter()
                .any(|change| normalize_path(Path::new(&entry.path)) == root.join(&change.path))
        });
        if manifest.entries.len() != changes.len()
            || manifest.entries.iter().any(|e| e.unreadable || e.was_dir)
        {
            return Err(CoreError::invalid("缺少完整文件备份，无法安全撤销"));
        }
        let filtered = CheckpointRecord {
            manifest: serde_json::to_string(&manifest)?,
            ..record.clone()
        };
        restore::RestoreTransaction::run_checked(
            &[filtered],
            |entries| {
                for entry in entries {
                    // Refuse a file replaced with a symlink rather than following it.
                    if std::fs::symlink_metadata(&entry.reported)
                        .is_ok_and(|m| !m.is_file() || m.file_type().is_symlink())
                    {
                        return Err(CoreError::invalid("目标文件类型已变化，无法安全撤销"));
                    }
                    let relative = normalize_path(&entry.reported)
                        .strip_prefix(&root)
                        .map_err(|_| CoreError::invalid("撤销路径越过工作区"))?
                        .to_string_lossy()
                        .replace('\\', "/");
                    let change = changes
                        .iter()
                        .find(|c| c.path == relative)
                        .ok_or_else(|| CoreError::invalid("撤销文件与快照不匹配"))?;
                    let before = entry
                        .backup
                        .as_ref()
                        .map(|path| read_bounded(path, MAX_TEXT_BYTES))
                        .transpose()?;
                    let current = if entry.target.try_exists().map_err(fs_error)? {
                        Some(read_bounded(&entry.target, MAX_TEXT_BYTES)?)
                    } else {
                        None
                    };
                    let patch = Self::review_diff(record, &change.path)?;
                    verify(change, before.as_deref(), current.as_deref(), &patch.text)?;
                }
                Ok(())
            },
            finalize,
        )
    }

    /// Net changes against first-write baselines. Failures remain visible as
    /// unavailable review; they never change a tool's real execution result.
    pub fn capture_after(&self, targets: &[PathBuf]) -> Result<()> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        for target in targets {
            let target = self.confined(target)?;
            let Some((index, entry)) = entries
                .iter()
                .enumerate()
                .find(|(_, e)| Path::new(&e.path) == target)
            else {
                continue;
            };
            let path = target
                .strip_prefix(&self.workspace_root)
                .map_err(|e| CoreError::other(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            let kind = match (entry.existed, target.exists()) {
                (false, false) => MutationKind::Unchanged,
                (false, true) => MutationKind::Created,
                (true, false) => MutationKind::Deleted,
                (true, true) => MutationKind::Modified,
            };
            let mut change = CheckpointFileChange {
                path,
                kind,
                additions: None,
                deletions: None,
                revision: String::new(),
                truncated: false,
                unavailable_reason: None,
                patch_file: None,
            };
            let patch = self.build_review_patch(index, entry, &target, &mut change);
            match patch {
                Ok(text) => {
                    change.revision = digest(text.as_bytes());
                    if change.kind != MutationKind::Unchanged {
                        let directory = self.storage_dir.join("reviews");
                        std::fs::create_dir_all(&directory).map_err(fs_error)?;
                        let filename = format!("{index}.patch");
                        let mut temporary =
                            tempfile::NamedTempFile::new_in(&directory).map_err(fs_error)?;
                        temporary.write_all(text.as_bytes()).map_err(fs_error)?;
                        temporary
                            .persist(directory.join(&filename))
                            .map_err(|e| fs_error(e.error))?;
                        change.patch_file = Some(filename);
                    }
                }
                Err(error) => {
                    change.unavailable_reason = Some(error.to_string());
                    change.revision = digest(
                        change
                            .unavailable_reason
                            .as_deref()
                            .unwrap_or_default()
                            .as_bytes(),
                    );
                }
            }
            let mut changes = self.review_files.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(existing) = changes.iter_mut().find(|c| c.path == change.path) {
                *existing = change;
            } else {
                changes.push(change);
            }
        }
        self.commit()?;
        Ok(())
    }

    fn build_review_patch(
        &self,
        index: usize,
        entry: &CheckpointEntry,
        target: &Path,
        change: &mut CheckpointFileChange,
    ) -> Result<String> {
        if entry.unreadable {
            return Err(CoreError::other("修改前备份不可读，无法还原本轮差异"));
        }
        if index >= MAX_REVIEW_PATCHES {
            return Err(CoreError::other("本轮变更文件较多，该文件未保存文本差异"));
        }
        if entry.was_dir || target.is_dir() {
            return Err(CoreError::other("目录变更，请在文件面板查看"));
        }
        let root = self.workspace_root.canonicalize().map_err(fs_error)?;
        let resolved = if target.exists() {
            target.canonicalize()
        } else {
            target.parent().unwrap_or(&root).canonicalize()
        }
        .map_err(fs_error)?;
        if !resolved.starts_with(&root) {
            return Err(CoreError::invalid("文件指向工作区外，未记录文本差异"));
        }
        let old = match entry.backup.as_deref() {
            Some(backup) => read_text(Path::new(backup))?,
            None if !entry.existed => String::new(),
            None => return Err(CoreError::other("修改前备份缺失")),
        };
        let new = if target.exists() {
            read_text(target)?
        } else {
            String::new()
        };
        if old == new && entry.existed == target.exists() {
            change.kind = MutationKind::Unchanged;
            change.additions = Some(0);
            change.deletions = Some(0);
            return Ok(String::new());
        }
        // Similar uses a deadline and retains a content-exact coarse result on
        // difficult inputs. No O(n*m) table on the async/UI execution threads.
        let diff = TextDiff::configure()
            .timeout(Duration::from_millis(100))
            .diff_lines(&old, &new);
        let mut additions = 0;
        let mut deletions = 0;
        for line in diff.iter_all_changes() {
            match line.tag() {
                ChangeTag::Insert => additions += 1,
                ChangeTag::Delete => deletions += 1,
                ChangeTag::Equal => {}
            }
        }
        change.additions = Some(additions);
        change.deletions = Some(deletions);
        let before = if entry.existed {
            format!("a/{}", change.path)
        } else {
            "/dev/null".into()
        };
        let after = if target.exists() {
            format!("b/{}", change.path)
        } else {
            "/dev/null".into()
        };
        let mut patch = diff
            .unified_diff()
            .context_radius(3)
            .header(&before, &after)
            .to_string();
        if patch.len() > MAX_PATCH_BYTES {
            let mut end = MAX_PATCH_BYTES;
            while !patch.is_char_boundary(end) {
                end -= 1;
            }
            end = patch[..end].rfind('\n').unwrap_or(end);
            patch.truncate(end);
            change.truncated = true;
        }
        Ok(patch)
    }

    pub fn review_files(record: &CheckpointRecord) -> Result<Option<Vec<CheckpointFileChange>>> {
        let manifest: CheckpointManifest = serde_json::from_str(&record.manifest)
            .map_err(|e| CoreError::Persistence(e.to_string()))?;
        Ok(manifest.review_version.map(|_| {
            manifest
                .review_files
                .into_iter()
                .filter(|c| c.kind != MutationKind::Unchanged)
                .collect()
        }))
    }

    pub fn review_diff(record: &CheckpointRecord, file_path: &str) -> Result<CheckpointReviewDiff> {
        let manifest: CheckpointManifest = serde_json::from_str(&record.manifest)
            .map_err(|e| CoreError::Persistence(e.to_string()))?;
        let change = manifest
            .review_files
            .iter()
            .find(|c| c.path == file_path)
            .ok_or_else(|| CoreError::not_found("该文件没有本轮差异记录"))?;
        let mut result = CheckpointReviewDiff {
            version: 1,
            text: String::new(),
            truncated: change.truncated,
            unavailable_reason: change.unavailable_reason.clone(),
        };
        if let Some(filename) = &change.patch_file {
            let path = Path::new(filename);
            if path.components().count() != 1
                || !matches!(path.components().next(), Some(Component::Normal(_)))
                || !filename.ends_with(".patch")
            {
                return Err(CoreError::invalid("invalid checkpoint review path"));
            }
            let root = Path::new(&manifest.storage_dir)
                .canonicalize()
                .map_err(fs_error)?;
            let patch = root
                .join("reviews")
                .join(filename)
                .canonicalize()
                .map_err(fs_error)?;
            if !patch.starts_with(&root) {
                return Err(CoreError::invalid("checkpoint review escapes storage"));
            }
            let bytes = read_bounded(&patch, MAX_PATCH_BYTES as u64)?;
            if digest(&bytes) != change.revision {
                return Err(CoreError::other("变更已更新，请刷新后重试"));
            }
            result.text = String::from_utf8(bytes).map_err(|e| CoreError::other(e.to_string()))?;
        }
        Ok(result)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path).map_err(fs_error)?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(fs_error)?;
    if bytes.len() as u64 > limit {
        return Err(CoreError::other("文件较大，未保存完整文本差异"));
    }
    Ok(bytes)
}
fn read_text(path: &Path) -> Result<String> {
    let bytes = read_bounded(path, MAX_TEXT_BYTES)?;
    if bytes.contains(&0) {
        return Err(CoreError::other("二进制文件，不显示文本差异"));
    }
    String::from_utf8(bytes).map_err(|_| CoreError::other("该文件不是 UTF-8 文本，不显示文本差异"))
}
