//! Targeted, revision-pinned GitHub downloads shared by preview and installation.
//!
//! Local policy (本地设计): four file downloads, a five-minute successful-channel
//! cache, and one retry reduce repeated network probes without changing the
//! scan/install boundary. Local HTTP fixtures exercise recovery, integrity,
//! size/path limits and compatibility with the desktop task boundary.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use deepagent_core::error::{CoreError, Result};
use futures::{stream, StreamExt, TryStreamExt};
use serde::Deserialize;
use sha1::{Digest, Sha1};

use super::{
    build_download_candidates, check_size_cap, GitTreeEntry, GitTreeResponse, GithubLocator,
    SkillsMpClient, TempSkillDir, DEFAULT_GITHUB_MIRRORS, DOWNLOAD_TIMEOUT, GITHUB_API_BASE,
    MAX_PACKAGE_BYTES, RAW_GITHUB_BASE, REQUEST_TIMEOUT, SKILL_FILE,
};

#[path = "git_metadata.rs"]
mod git_metadata;

#[derive(Debug)]
enum FetchError {
    ApiQuota,
    Other(CoreError),
}

impl From<CoreError> for FetchError {
    fn from(error: CoreError) -> Self {
        Self::Other(error)
    }
}

impl From<FetchError> for CoreError {
    fn from(error: FetchError) -> Self {
        match error {
            FetchError::ApiQuota => CoreError::other("GitHub API rate limit exhausted"),
            FetchError::Other(error) => error,
        }
    }
}

const METADATA_LIMIT: u64 = 8 * 1024 * 1024;
const DOWNLOAD_CONCURRENCY: usize = 4;
const PREFERRED_CHANNEL_TTL: Duration = Duration::from_secs(300);

pub(super) struct DownloadChannels {
    pub(super) api_base: String,
    pub(super) raw_base: String,
    pub(super) mirrors: Vec<String>,
    preferred: Mutex<HashMap<String, (usize, Instant)>>,
}

impl Default for DownloadChannels {
    fn default() -> Self {
        Self {
            api_base: GITHUB_API_BASE.into(),
            raw_base: RAW_GITHUB_BASE.into(),
            mirrors: DEFAULT_GITHUB_MIRRORS
                .iter()
                .map(|value| (*value).into())
                .collect(),
            preferred: Mutex::new(HashMap::new()),
        }
    }
}

impl DownloadChannels {
    fn order(&self, origin: &str, count: usize) -> Vec<usize> {
        let mut order: Vec<_> = (0..count).collect();
        if let Ok(cache) = self.preferred.lock() {
            if let Some(&(channel, saved)) = cache.get(origin) {
                if channel < count && saved.elapsed() < PREFERRED_CHANNEL_TTL {
                    order.remove(channel);
                    order.insert(0, channel);
                }
            }
        }
        // One bounded retry after visiting all channels, including direct-only downloads.
        order.push(order[0]);
        order
    }

    fn remember(&self, origin: &str, channel: usize, success: bool) {
        if let Ok(mut cache) = self.preferred.lock() {
            if success {
                cache.insert(origin.into(), (channel, Instant::now()));
            } else if cache
                .get(origin)
                .is_some_and(|&(cached, _)| cached == channel)
            {
                cache.remove(origin);
            }
        }
    }
}

#[derive(Deserialize)]
struct CommitSnapshot {
    sha: String,
    commit: CommitMetadata,
}

#[derive(Deserialize)]
struct CommitMetadata {
    tree: TreeId,
}

#[derive(Deserialize)]
struct TreeId {
    sha: String,
}

fn github_url(base: &str, segments: &[&str]) -> Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(base)
        .map_err(|error| CoreError::other(format!("invalid GitHub endpoint: {error}")))?;
    url.path_segments_mut()
        .map_err(|()| CoreError::invalid("GitHub endpoint cannot contain path segments"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

fn valid_sha(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_path(path: &str) -> Result<()> {
    if path.is_empty()
        || path.contains(['\\', ':'])
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(CoreError::invalid(format!("unsafe skill path: {path:?}")));
    }
    Ok(())
}

fn git_blob_sha(bytes: &[u8]) -> String {
    let mut digest = Sha1::new();
    digest.update(format!("blob {}\0", bytes.len()).as_bytes());
    digest.update(bytes);
    format!("{:x}", digest.finalize())
}

fn describe_http_error(error: &reqwest::Error) -> String {
    let mut description = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        description.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    description
}

async fn read_bounded(mut response: reqwest::Response, limit: u64) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|size| size > limit) {
        return Err(CoreError::invalid(format!(
            "response exceeds {limit} byte limit"
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| CoreError::other(format!("read body: {}", describe_http_error(&error))))?
    {
        if (bytes.len() as u64).saturating_add(chunk.len() as u64) > limit {
            return Err(CoreError::invalid(format!(
                "response exceeds {limit} byte limit"
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

impl SkillsMpClient {
    async fn github_get<T>(
        &self,
        url: &reqwest::Url,
        label: &str,
        timeout: Duration,
        limit: u64,
        decode: impl Fn(Vec<u8>) -> Result<T>,
    ) -> Result<T, FetchError> {
        let mirrors: Vec<_> = self.github.mirrors.iter().map(String::as_str).collect();
        let candidates = build_download_candidates(url.as_str(), &mirrors);
        self.github_get_candidates(&candidates, label, timeout, limit, decode)
            .await
    }

    async fn github_get_candidates<T>(
        &self,
        candidates: &[String],
        label: &str,
        timeout: Duration,
        limit: u64,
        decode: impl Fn(Vec<u8>) -> Result<T>,
    ) -> Result<T, FetchError> {
        let direct = candidates
            .first()
            .ok_or_else(|| CoreError::invalid("no GitHub channel"))?;
        let origin = reqwest::Url::parse(direct)
            .map_err(|error| CoreError::invalid(format!("invalid GitHub URL: {error}")))?
            .origin()
            .ascii_serialization();
        let mut failures = Vec::new();
        for channel in self.github.order(&origin, candidates.len()) {
            let url = &candidates[channel];
            let result = match self.http.get(url).timeout(timeout).send().await {
                Ok(response) => {
                    let status = response.status();
                    // A direct 404/401/422 describes the resource, rather than a broken mirror.
                    if channel == 0 && matches!(status.as_u16(), 401 | 404 | 422) {
                        return Err(
                            CoreError::other(format!("{label} {url}: HTTP {status}")).into()
                        );
                    }
                    if status.is_success() {
                        read_bounded(response, limit).await.and_then(&decode)
                    } else {
                        if channel == 0
                            && direct.starts_with(&self.github.api_base)
                            && (status.as_u16() == 429
                                || (status.as_u16() == 403
                                    && response
                                        .headers()
                                        .get("x-ratelimit-remaining")
                                        .is_some_and(|v| v == "0")))
                        {
                            tracing::warn!(%status, %label, "GitHub API rate limit exhausted");
                            return Err(FetchError::ApiQuota);
                        }
                        Err(CoreError::other(format!("HTTP {status}")))
                    }
                }
                Err(error) => Err(CoreError::other(describe_http_error(&error))),
            };
            self.github.remember(&origin, channel, result.is_ok());
            match result {
                Ok(value) => {
                    if channel > 0 {
                        tracing::info!(channel, url = %url, "{label} completed via GitHub mirror");
                    }
                    return Ok(value);
                }
                Err(error) => {
                    tracing::warn!(channel, url = %url, error = %error, "{label} channel failed");
                    failures.push(format!("{url}: {error}"));
                }
            }
        }
        Err(CoreError::other(format!("{label} failed: {}", failures.join("; "))).into())
    }

    /// Fetch a preview through the same bounded, mirror-aware transport as installation.
    pub async fn fetch_raw_skill_md(&self, loc: &GithubLocator) -> Result<String> {
        let mut segments = vec![loc.owner.as_str(), loc.repo.as_str(), loc.branch.as_str()];
        segments.extend(loc.path.split('/').filter(|part| !part.is_empty()));
        segments.push(SKILL_FILE);
        let url = github_url(&self.github.raw_base, &segments)?;
        self.github_get(
            &url,
            "fetch SKILL.md",
            REQUEST_TIMEOUT,
            MAX_PACKAGE_BYTES,
            |bytes| {
                String::from_utf8(bytes).map_err(|error| {
                    CoreError::other(format!("SKILL.md is not valid UTF-8: {error}"))
                })
            },
        )
        .await
        .map_err(Into::into)
    }

    async fn github_snapshot(&self, loc: &GithubLocator) -> Result<CommitSnapshot, FetchError> {
        // The list endpoint avoids the potentially large file diffs on GET /commits/{ref}.
        let mut url = github_url(
            &self.github.api_base,
            &["repos", &loc.owner, &loc.repo, "commits"],
        )?;
        url.query_pairs_mut()
            .append_pair("sha", &loc.branch)
            .append_pair("per_page", "1");
        self.github_get(
            &url,
            "resolve skill revision",
            REQUEST_TIMEOUT,
            METADATA_LIMIT,
            |bytes| {
                let commits: Vec<CommitSnapshot> = serde_json::from_slice(&bytes)
                    .map_err(|error| CoreError::other(format!("parse commit response: {error}")))?;
                commits
                    .into_iter()
                    .next()
                    .filter(|commit| valid_sha(&commit.sha) && valid_sha(&commit.commit.tree.sha))
                    .ok_or_else(|| CoreError::invalid("GitHub returned no valid commit snapshot"))
            },
        )
        .await
    }

    async fn github_tree(
        &self,
        loc: &GithubLocator,
        sha: &str,
        recursive: bool,
    ) -> Result<GitTreeResponse, FetchError> {
        let mut url = github_url(
            &self.github.api_base,
            &["repos", &loc.owner, &loc.repo, "git", "trees", sha],
        )?;
        if recursive {
            url.query_pairs_mut().append_pair("recursive", "1");
        }
        self.github_get(
            &url,
            "fetch skill directory",
            REQUEST_TIMEOUT,
            METADATA_LIMIT,
            |bytes| {
                let tree: GitTreeResponse = serde_json::from_slice(&bytes).map_err(|error| {
                    CoreError::other(format!("parse git tree response: {error}"))
                })?;
                if tree.sha != sha || tree.truncated {
                    return Err(CoreError::invalid(
                        "GitHub returned a mismatched or truncated skill tree",
                    ));
                }
                Ok(tree)
            },
        )
        .await
    }

    async fn api_subtree(
        &self,
        loc: &GithubLocator,
        mut sha: String,
    ) -> Result<Vec<GitTreeEntry>, FetchError> {
        let path = loc.path.trim_matches('/');
        for segment in path.split('/').filter(|part| !part.is_empty()) {
            let parent = self.github_tree(loc, &sha, false).await?;
            let entry = parent
                .tree
                .into_iter()
                .find(|entry| entry.path == segment)
                .ok_or_else(|| {
                    CoreError::invalid(format!("skill directory {segment:?} not found in {path:?}"))
                })?;
            if entry.kind != "tree" || entry.mode != "040000" || !valid_sha(&entry.sha) {
                return Err(CoreError::invalid(format!(
                    "skill path is not a regular directory: {segment:?}"
                ))
                .into());
            }
            sha = entry.sha;
        }
        let tree = self.github_tree(loc, &sha, true).await?;
        if tree
            .tree
            .iter()
            .any(|entry| entry.kind == "blob" && entry.size.is_none())
        {
            return Err(CoreError::invalid("skill blob has no size").into());
        }
        Ok(tree.tree)
    }

    /// Download only the selected skill tree, pinned to one commit and verified per blob.
    pub async fn download_skill_to_temp(&self, loc: &GithubLocator) -> Result<TempSkillDir> {
        self.download_with_fallback(loc, |reference| git_metadata::fetch(loc, reference))
            .await
    }

    async fn download_with_fallback<F, Fut>(
        &self,
        loc: &GithubLocator,
        fallback: F,
    ) -> Result<TempSkillDir>
    where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = Result<(String, Vec<GitTreeEntry>)>>,
    {
        let path = loc.path.trim_matches('/');
        if !path.is_empty() {
            validate_path(path)?;
        }
        // Once resolved, keep the exact commit even if quota runs out mid-walk.
        let mut reference = loc.branch.clone();
        let selected = match self.github_snapshot(loc).await {
            Ok(snapshot) => {
                reference = snapshot.sha;
                self.api_subtree(loc, snapshot.commit.tree.sha).await
            }
            Err(error) => Err(error),
        };
        let (commit, entries) = match selected {
            Ok(entries) => (reference, entries),
            Err(FetchError::ApiQuota) => fallback(reference).await.map_err(|error| {
                tracing::warn!(%error, "Git metadata fallback failed");
                CoreError::other(format!(
                    "GitHub API 请求额度已用完，无法通过 Git 获取技能目录。{error} 请稍后重试。"
                ))
            })?,
            Err(FetchError::Other(error)) => return Err(error),
        };
        let mut total = 0u64;
        let mut seen = HashSet::new();
        for entry in &entries {
            validate_path(&entry.path)?;
            let key = if cfg!(windows) {
                entry.path.to_lowercase()
            } else {
                entry.path.clone()
            };
            if !seen.insert(key) || !valid_sha(&entry.sha) {
                return Err(CoreError::invalid(
                    "duplicate path or invalid SHA in skill directory",
                ));
            }
            match (entry.kind.as_str(), entry.mode.as_str()) {
                ("tree", "040000") => {}
                ("blob", "100644" | "100755") => {
                    let size = entry.size.unwrap_or_default();
                    total = total
                        .checked_add(size)
                        .ok_or_else(|| CoreError::invalid("skill size overflow"))?;
                    check_size_cap(total)?;
                }
                _ => {
                    return Err(CoreError::invalid(
                        "skill subtree contains symlinks, submodules or unsupported entries",
                    ))
                }
            }
        }
        if !entries
            .iter()
            .any(|entry| entry.path == SKILL_FILE && entry.kind == "blob")
        {
            return Err(CoreError::invalid(
                "skill directory has no SKILL.md at its root",
            ));
        }
        let tmp = tempfile::TempDir::new()
            .map_err(|error| CoreError::other(format!("create skill tempdir: {error}")))?;
        // The installer derives the public slash id from the source directory.
        // Keep TempDir's random component one level above the skill itself.
        let leaf = if path.is_empty() {
            &loc.repo
        } else {
            path.rsplit('/').next().unwrap()
        };
        let id = crate::loader::marketplace_id(leaf)
            .ok_or_else(|| CoreError::invalid("skill directory has no usable id"))?;
        let skill_root = tmp.path().join(id);
        let root = &skill_root;
        let commit = commit.as_str();
        // ls-tree has no blob sizes. Stream those files one at a time against
        // the remaining package budget; API-sized downloads stay concurrent.
        let concurrency = if entries.iter().any(|e| e.kind == "blob" && e.size.is_none()) {
            1
        } else {
            DOWNLOAD_CONCURRENCY
        };
        let downloaded = std::sync::atomic::AtomicU64::new(0);
        let used = &downloaded;
        // Own each entry in its download future so the stream remains Send
        // across the desktop command's task boundary.
        let blobs: Vec<_> = entries
            .into_iter()
            .filter(|entry| entry.kind == "blob")
            .collect();
        stream::iter(blobs)
            .map(|entry| async move {
                let mut segments = vec![loc.owner.as_str(), loc.repo.as_str(), commit];
                segments.extend(path.split('/').filter(|part| !part.is_empty()));
                segments.extend(entry.path.split('/'));
                let url = github_url(&self.github.raw_base, &segments)?;
                let bytes = self
                    .github_get(
                        &url,
                        "fetch skill file",
                        DOWNLOAD_TIMEOUT,
                        entry.size.unwrap_or_else(|| {
                            MAX_PACKAGE_BYTES - used.load(std::sync::atomic::Ordering::Relaxed)
                        }),
                        |bytes| {
                            if entry.size.is_some_and(|size| size != bytes.len() as u64)
                                || git_blob_sha(&bytes) != entry.sha
                            {
                                return Err(CoreError::invalid(format!(
                                    "Git blob integrity check failed for {}",
                                    entry.path
                                )));
                            }
                            Ok(bytes)
                        },
                    )
                    .await?;
                used.fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed);
                let target = root.join(&entry.path);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        CoreError::other(format!("create skill directory: {error}"))
                    })?;
                }
                std::fs::write(&target, bytes).map_err(|error| {
                    CoreError::other(format!("write skill file {}: {error}", entry.path))
                })
            })
            .buffer_unordered(concurrency)
            .try_collect::<Vec<_>>()
            .await?;
        tracing::info!(%commit, path, files_bytes = downloaded.into_inner(), "skill directory downloaded and verified");
        Ok(TempSkillDir {
            root: skill_root,
            _tmp: tmp,
        })
    }

    #[cfg(test)]
    async fn http_get_bytes_from_candidates(
        &self,
        candidates: &[String],
        label: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        self.github_get_candidates(candidates, label, timeout, MAX_PACKAGE_BYTES, Ok)
            .await
            .map_err(Into::into)
    }
}

#[cfg(test)]
#[path = "../marketplace_http_tests.rs"]
mod http_tests;
