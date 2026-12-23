//! Fixed upstream recipes. Model input cannot supply URLs, packages or versions.
use super::*;
use crate::runtime_service::{
    ArchiveKind, Platform, RuntimeArtifact, RuntimeEntry, RuntimeFileArtifact,
};
use deepagent_tools::ToolExecutionContext;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
#[path = "releases/command.rs"]
mod command;

#[derive(Clone)]
pub(super) struct Release {
    pub entry: RuntimeEntry,
    pub source: String,
    pub warnings: Vec<String>,
}

pub(super) struct Lookup<'a> {
    pub downloader: &'a dyn crate::runtime_service::Downloader,
    pub scratch: &'a std::path::Path,
    pub control: &'a ToolExecutionContext,
}

async fn get(url: &str, context: &Lookup<'_>) -> Result<Value> {
    // These URLs are fixed by recipes below, never accepted from model input.
    // Use the same proxy-aware resource transport as the actual payload.
    std::fs::create_dir_all(context.scratch)
        .map_err(|e| CoreError::other(format!("CLI metadata cache: {e}")))?;
    let temporary = tempfile::Builder::new()
        .prefix("lookup-")
        .tempdir_in(context.scratch)
        .map_err(|e| CoreError::other(e.to_string()))?;
    let file = temporary.path().join("metadata");
    let token = context.control.cancellation_token().child_token();
    let size_cancel = token.clone();
    let oversized = Arc::new(AtomicBool::new(false));
    let size_flag = oversized.clone();
    let progress = move |count: u64, total: Option<u64>| {
        if count > 1024 * 1024 || total.is_some_and(|n| n > 1024 * 1024) {
            size_flag.store(true, Ordering::Release);
            size_cancel.cancel();
        }
    };
    let future = context.downloader.download(url, &file, &token, &progress);
    tokio::pin!(future);
    let result = tokio::select! {biased;_=context.control.cancelled()=>{token.cancel();let _=future.await;return Err(CoreError::other("CLI metadata lookup cancelled"));},result=tokio::time::timeout(Duration::from_secs(30),&mut future)=>match result{Ok(result)=>result,Err(_)=>{token.cancel();let _=future.await;return Err(CoreError::other("official CLI metadata lookup timed out"));}}};
    if oversized.load(Ordering::Acquire) {
        return Err(CoreError::invalid("official CLI metadata exceeds 1 MiB"));
    }
    result?;
    let bytes = std::fs::read(&file).map_err(|e| CoreError::other(e.to_string()))?;
    if bytes.len() > 1024 * 1024 {
        return Err(CoreError::invalid("official CLI metadata exceeds 1 MiB"));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| CoreError::invalid("official CLI metadata is not UTF-8"))?;
    Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

fn version(value: &str) -> Result<String> {
    let value = value.trim().trim_start_matches('v');
    if value.is_empty()
        || value.len() > 80
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
    {
        return Err(CoreError::invalid("invalid upstream release version"));
    }
    Ok(value.into())
}
fn field<'a>(v: &'a Value, name: &str) -> Result<&'a str> {
    v[name]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| CoreError::other(format!("official release metadata missing {name}")))
}

pub(super) fn npm_part(meta: &Value, path: &str) -> Result<RuntimeFileArtifact> {
    use base64::Engine;
    let url = field(&meta["dist"], "tarball")?;
    let parsed =
        reqwest::Url::parse(url).map_err(|_| CoreError::invalid("invalid npm tarball URL"))?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("registry.npmjs.org")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return Err(CoreError::invalid("npm tarball outside official registry"));
    }
    let sri = field(&meta["dist"], "integrity")?
        .split_whitespace()
        .find_map(|part| part.strip_prefix("sha512-"))
        .ok_or_else(|| CoreError::invalid("npm release has no SHA-512 integrity"))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(sri)
        .map_err(|_| CoreError::invalid("invalid npm SHA-512"))?;
    if bytes.len() != 64 {
        return Err(CoreError::invalid("invalid npm SHA-512 length"));
    }
    Ok(RuntimeFileArtifact {
        path: path.into(),
        url: url.into(),
        mirror_urls: vec![],
        sha256: None,
        sha512: Some(bytes.iter().map(|b| format!("{b:02x}")).collect()),
        size_bytes: None,
    })
}

pub(super) async fn latest(id: &str, context: &Lookup<'_>) -> Result<Release> {
    if Platform::current() != Platform::WindowsX64 {
        return Err(CoreError::invalid(
            "managed CLI recipes currently support Windows x64",
        ));
    }
    if let Some(recipe) = command::recipe(id) {
        return command::latest(recipe, context).await;
    }
    let mut artifact = RuntimeArtifact {
        url: String::new(),
        mirror_urls: vec![],
        sha256: None,
        dest_subdir: "payload".into(),
        file_name: String::new(),
        archive: ArchiveKind::Raw,
        probe: None,
        files: vec![],
        allow_unpinned_files: false,
    };
    let (version, probe, source, warnings): (String, String, String, Vec<String>) = match id {
        "codex" | "claude-code" | "gemini" | "qwen-code" => {
            let (package, probe) = match id {
                "codex" => (
                    "@openai/codex",
                    "main/package/vendor/x86_64-pc-windows-msvc/bin/codex.exe",
                ),
                "claude-code" => (
                    "@anthropic-ai/claude-code-win32-x64",
                    "main/package/claude.exe",
                ),
                "gemini" => ("@google/gemini-cli", "main/package/bundle/gemini.js"),
                _ => ("@qwen-code/qwen-code", "main/package/cli-entry.js"),
            };
            let metadata = get(
                &format!(
                    "https://registry.npmjs.org/{}/latest",
                    package.replace('/', "%2f")
                ),
                context,
            )
            .await?;
            let v = version(field(&metadata, "version")?)?;
            let payload = if id == "codex" {
                get(
                    &format!("https://registry.npmjs.org/@openai%2fcodex/{v}-win32-x64"),
                    context,
                )
                .await?
            } else {
                metadata
            };
            artifact.files.push(npm_part(&payload, "main")?);
            artifact.archive = ArchiveKind::TarGzBundle;
            let warnings = if matches!(id, "gemini" | "qwen-code") {
                vec!["安装核心 CLI；上游可选的音频、剪贴板及原生扩展未安装，相关扩展能力不作为验收结果".into()]
            } else {
                vec![]
            };
            (v, probe.into(), format!("npm:{package}"), warnings)
        }
        "kimi-code" => {
            let v = version(
                get("https://code.kimi.com/kimi-code/latest", context)
                    .await?
                    .as_str()
                    .ok_or_else(|| CoreError::invalid("invalid Kimi version response"))?,
            )?;
            let manifest = get(
                &format!("https://code.kimi.com/kimi-code/binaries/{v}/manifest.json"),
                context,
            )
            .await?;
            let platform = &manifest["platforms"]["win32-x64"];
            let file = field(platform, "filename")?;
            if file != "kimi-code-win32-x64.exe" {
                return Err(CoreError::invalid("unexpected Kimi platform filename"));
            }
            let hash = field(platform, "checksum")?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(CoreError::invalid("invalid Kimi checksum"));
            }
            artifact.url = format!("https://code.kimi.com/kimi-code/binaries/{v}/{file}");
            artifact.sha256 = Some(hash.into());
            artifact.file_name = "kimi.exe".into();
            (
                v,
                "kimi.exe".into(),
                "https://code.kimi.com/kimi-code".into(),
                vec![],
            )
        }
        "grok-build" => {
            let v = version(
                get("https://x.ai/cli/stable", context)
                    .await?
                    .as_str()
                    .ok_or_else(|| CoreError::invalid("invalid Grok version response"))?,
            )?;
            artifact.url = format!("https://x.ai/cli/grok-{v}-windows-x86_64.exe");
            artifact.file_name = "grok.exe".into();
            (
                v,
                "grok.exe".into(),
                "https://x.ai/cli".into(),
                vec!["上游安装器未提供校验值；下载使用官方 HTTPS，安装后记录本地 SHA-256".into()],
            )
        }
        "mimo-code" => {
            let base = "https://mimocode.cnbj1.mi-fds.com/mimocode/mimocode/releases";
            let v = version(
                get(&format!("{base}/latest"), context)
                    .await?
                    .as_str()
                    .ok_or_else(|| CoreError::invalid("invalid MiMo version response"))?,
            )?;
            artifact.url = format!("{base}/v{v}/mimocode-windows-x64-baseline.zip");
            artifact.file_name = "mimo.exe".into();
            artifact.archive = ArchiveKind::ZipSingleFile;
            (
                v,
                "mimo.exe".into(),
                base.into(),
                vec!["上游安装器未提供校验值；下载使用官方 HTTPS，安装后记录本地 SHA-256".into()],
            )
        }
        _ => return Err(CoreError::invalid("unknown official CLI recipe")),
    };
    artifact.probe = Some(probe.clone());
    Ok(Release {
        entry: RuntimeEntry {
            id: format!("agent-cli-{id}"),
            name: id.into(),
            version,
            capability: "agent-cli".into(),
            size_bytes: 0,
            artifacts: std::collections::HashMap::from([(Platform::current(), artifact)]),
            probe,
            system_probe_paths: vec![],
        },
        source,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_metadata_cannot_redirect_installs_or_omit_integrity() {
        use base64::Engine;
        let sri = base64::engine::general_purpose::STANDARD.encode([7u8; 64]);
        let mut meta = json!({"dist":{"tarball":"https://registry.npmjs.org/fixture/-/fixture-1.0.0.tgz","integrity":format!("sha512-{sri}")}});
        assert_eq!(
            npm_part(&meta, "main").unwrap().sha512.unwrap(),
            "07".repeat(64)
        );
        meta["dist"]["tarball"] = json!("https://evil.test/payload.tgz");
        assert!(npm_part(&meta, "main").is_err());
        meta["dist"]["tarball"] = json!("https://registry.npmjs.org/a.tgz");
        meta["dist"]["integrity"] = json!("sha1-abc");
        assert!(npm_part(&meta, "main").is_err());
        assert!(version("../escape").is_err());
    }
}
