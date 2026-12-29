//! Read only Git objects in a disposable bare repository. Never check out
//! upstream content, run hooks, prompt for credentials or fetch submodules.

use super::{valid_sha, CoreError, GitTreeEntry, GithubLocator, Result, METADATA_LIMIT};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

async fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(dir)
        .env_remove("SSH_ASKPASS")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "https")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "-c",
            "credential.helper=",
            "-c",
            "core.askPass=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "fetch.fsckObjects=true",
        ])
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::other(format!("请确认已安装 Git 并可从 PATH 启动（{e}）。")))?;
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .take(METADATA_LIMIT + 1)
        .read_to_end(&mut output)
        .await
        .map_err(|e| CoreError::other(format!("读取 Git 目录失败（{e}）。")))?;
    if output.len() as u64 > METADATA_LIMIT {
        return Err(CoreError::invalid("Git 目录超出大小限制。"));
    }
    let status = child
        .wait()
        .await
        .map_err(|e| CoreError::other(e.to_string()))?;
    if !status.success() {
        return Err(CoreError::other(format!(
            "Git {} 失败（{status}）。",
            args[0]
        )));
    }
    Ok(output)
}

pub(super) fn parse_tree(bytes: &[u8]) -> Result<Vec<GitTreeEntry>> {
    let invalid = || CoreError::invalid("invalid Git tree listing");
    let listing = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    listing
        .strip_suffix('\0')
        .ok_or_else(invalid)?
        .split('\0')
        .map(|record| {
            let (metadata, path) = record.split_once('\t').ok_or_else(invalid)?;
            let (mode, rest) = metadata.split_once(' ').ok_or_else(invalid)?;
            let (kind, sha) = rest.split_once(' ').ok_or_else(invalid)?;
            if !valid_sha(sha) {
                return Err(invalid());
            }
            Ok(GitTreeEntry {
                mode: mode.into(),
                kind: kind.into(),
                sha: sha.into(),
                path: path.into(),
                size: None,
            })
        })
        .collect()
}

pub(super) async fn fetch(
    loc: &GithubLocator,
    reference: String,
) -> Result<(String, Vec<GitTreeEntry>)> {
    for part in [&loc.owner, &loc.repo] {
        if matches!(part.as_str(), "" | "." | "..")
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(CoreError::invalid("invalid GitHub repository"));
        }
    }
    if reference.is_empty()
        || reference.starts_with(['-', '+', '^'])
        || reference.contains([':', '*'])
        || reference.chars().any(char::is_control)
    {
        return Err(CoreError::invalid("invalid Git reference"));
    }
    let url = format!("https://github.com/{}/{}.git", loc.owner, loc.repo);
    let temp = tempfile::tempdir().map_err(|e| CoreError::other(e.to_string()))?;
    let dir = temp.path();
    tokio::time::timeout(Duration::from_secs(45), async {
        git(dir, &["init", "--bare", "--template=", "--quiet"]).await?;
        git(
            dir,
            &[
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-recurse-submodules",
                "--depth=1",
                "--filter=blob:none",
                "--no-auto-maintenance",
                "--",
                &url,
                &reference,
            ],
        )
        .await?;
        let id = git(dir, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"]).await?;
        let commit = String::from_utf8_lossy(&id).trim().to_owned();
        if !valid_sha(&commit)
            || (valid_sha(&reference) && !commit.eq_ignore_ascii_case(&reference))
        {
            return Err(CoreError::invalid("Git commit mismatch"));
        }
        let tree = format!("{commit}:{}", loc.path.trim_matches('/'));
        let listing = git(dir, &["ls-tree", "-r", "-t", "-z", &tree]).await?;
        let entries = parse_tree(&listing)?;
        tracing::info!(%commit, "Resolved skill metadata via Git");
        Ok((commit, entries))
    })
    .await
    .map_err(|_| CoreError::other("Git 请求超时。"))?
}
