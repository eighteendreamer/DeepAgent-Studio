//! Official portable releases; URLs and executable members are fixed recipes.
use super::*;

pub(super) struct Recipe {
    id: &'static str,
    repo: &'static str,
    asset: &'static str,
    member: &'static str,
}
pub(super) fn recipe(id: &str) -> Option<Recipe> {
    let (id, repo, asset, member) = match id {
        "himalaya" => (
            "himalaya",
            "pimalaya/himalaya",
            "himalaya.x86_64-windows.zip",
            "himalaya.exe",
        ),
        "google-workspace" => (
            "google-workspace",
            "googleworkspace/cli",
            "google-workspace-cli-x86_64-pc-windows-msvc.zip",
            "gws.exe",
        ),
        "github-cli" => (
            "github-cli",
            "cli/cli",
            "gh_{version}_windows_amd64.zip",
            "bin/gh.exe",
        ),
        "pandoc" => (
            "pandoc",
            "jgm/pandoc",
            "pandoc-{version}-windows-x86_64.zip",
            "pandoc-{version}/pandoc.exe",
        ),
        "typst" => (
            "typst",
            "typst/typst",
            "typst-x86_64-pc-windows-msvc.zip",
            "typst-x86_64-pc-windows-msvc/typst.exe",
        ),
        "rclone" => (
            "rclone",
            "rclone/rclone",
            "rclone-v{version}-windows-amd64.zip",
            "rclone-v{version}-windows-amd64/rclone.exe",
        ),
        _ => return None,
    };
    Some(Recipe {
        id,
        repo,
        asset,
        member,
    })
}

pub(super) fn from_metadata(recipe: Recipe, meta: &Value) -> Result<Release> {
    let tag = field(meta, "tag_name")?;
    let v = version(tag)?;
    let filename = recipe.asset.replace("{version}", &v);
    let asset = meta["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|asset| asset["name"] == filename))
        .ok_or_else(|| CoreError::other("official Windows x64 portable asset missing"))?;
    let url = field(asset, "browser_download_url")?;
    let expected = format!(
        "https://github.com/{}/releases/download/{tag}/{filename}",
        recipe.repo
    );
    if url != expected {
        return Err(CoreError::invalid(
            "portable release outside official recipe",
        ));
    }
    let hash = field(asset, "digest")?
        .strip_prefix("sha256:")
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| CoreError::invalid("official portable asset has no SHA-256 digest"))?;
    let probe = recipe.member.replace("{version}", &v);
    let artifact = RuntimeArtifact {
        url: url.into(),
        mirror_urls: vec![],
        sha256: Some(hash.to_lowercase()),
        dest_subdir: "payload".into(),
        file_name: filename,
        archive: ArchiveKind::Zip,
        probe: Some(probe.clone()),
        files: vec![],
        allow_unpinned_files: false,
    };
    Ok(Release {
        entry: RuntimeEntry {
            id: format!("agent-cli-{}", recipe.id),
            name: recipe.id.into(),
            version: v,
            capability: "command-cli".into(),
            size_bytes: asset["size"].as_u64().unwrap_or(0),
            artifacts: std::collections::HashMap::from([(Platform::WindowsX64, artifact)]),
            probe,
            system_probe_paths: vec![],
        },
        source: format!("https://github.com/{}/releases", recipe.repo),
        warnings: vec!["命令型 CLI 校验版本；不执行 ACP 握手，不代表邮箱或云服务账户已配置".into()],
    })
}

pub(super) async fn latest(recipe: Recipe, context: &Lookup<'_>) -> Result<Release> {
    let meta = get(
        &format!(
            "https://api.github.com/repos/{}/releases/latest",
            recipe.repo
        ),
        context,
    )
    .await?;
    from_metadata(recipe, &meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_official_release_metadata_resolves_all_six_portable_recipes() {
        let snapshots: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/command_cli_releases.json"
        ))
        .unwrap();
        assert_eq!(snapshots.len(), 6);
        for snapshot in snapshots {
            let release = from_metadata(
                recipe(snapshot["cli_id"].as_str().unwrap()).unwrap(),
                &snapshot,
            )
            .unwrap();
            let artifact = &release.entry.artifacts[&Platform::WindowsX64];
            assert_eq!(
                format!("sha256:{}", artifact.sha256.as_ref().unwrap()),
                snapshot["assets"][0]["digest"]
            );
            assert!(release.entry.probe.ends_with(".exe"));
        }
    }
    #[test]
    fn portable_recipe_rejects_redirects_missing_digests_and_unrecognized_archives() {
        let mut metadata = serde_json::json!({"tag_name":"v3.0.0","assets":[{"name":"himalaya.x86_64-windows.zip","browser_download_url":"https://github.com/pimalaya/himalaya/releases/download/v3.0.0/himalaya.x86_64-windows.zip","digest":format!("sha256:{}","ab".repeat(32))}]});
        let release = from_metadata(recipe("himalaya").unwrap(), &metadata).unwrap();
        assert_eq!(release.entry.probe, "himalaya.exe");
        metadata["assets"][0]["browser_download_url"] =
            serde_json::json!("https://evil.test/himalaya.zip");
        assert!(from_metadata(recipe("himalaya").unwrap(), &metadata).is_err());
        metadata["assets"][0]["digest"] = Value::Null;
        assert!(from_metadata(recipe("himalaya").unwrap(), &metadata).is_err());
        assert!(recipe("unknown").is_none());
    }
}
