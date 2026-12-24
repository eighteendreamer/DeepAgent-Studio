//! Explicit dependency installation for packaged plugins. Never called from MCP.
use super::*;

pub(super) const PENDING_MESSAGE: &str = "插件依赖未就绪，请在插件详情中安装或修复依赖。";

pub(super) fn input_digest(package: &[u8], lock: impl Read) -> std::io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(package));
    std::io::copy(&mut lock.take(16 * 1024 * 1024 + 1), &mut hash).and_then(|size| {
        if size > 16 * 1024 * 1024 {
            Err(std::io::Error::other(
                "plugin dependency lockfile too large",
            ))
        } else {
            Ok(hash.finalize().into())
        }
    })
}

impl RuntimePayloadInspection {
    fn inputs_match(&self, root: &Path) -> bool {
        let Some(expected) = self.node_inputs else {
            return false;
        };
        let Ok(package) = std::fs::read(root.join("package.json")) else {
            return false;
        };
        let Ok(lock) = File::open(root.join("package-lock.json")) else {
            return false;
        };
        input_digest(&package, lock).is_ok_and(|actual| actual == expected)
    }

    pub(super) fn dependencies_pending(&self, data: &Path) -> bool {
        if self.node_inputs.is_none() || !self.errors.is_empty() {
            return false;
        }
        let root = data.join("runtime");
        !self.inputs_match(&root)
            || !root.join("node_modules/.package-lock.json").is_file()
            || self.entrypoints.iter().any(|entry| {
                !resolve_existing_within(&root, &root.join(entry)).is_ok_and(|p| p.is_file())
            })
    }
}

impl PluginService {
    /// Only enabled built-ins are eligible for the first-run timeline.
    pub fn pending_builtin_dependencies(&self) -> Result<Vec<(String, String)>> {
        let state = self.load_state()?;
        let loaded = self.load_plugins_in_scope();
        let dependencies = self.dependency_outcome(&loaded, &state);
        Ok(loaded
            .iter()
            .filter(|p| p.origin == PluginOrigin::BuiltIn && p.root.join("runtime.zip").is_file())
            .map(|p| self.dto_from_loaded(p, &loaded, &state, &dependencies))
            .filter(|p| p.dependencies_pending)
            .map(|p| (p.id, p.display_name))
            .collect())
    }

    /// The caller supplies a host-selected environment, never a command, cwd
    /// or package from the webview. Personal packages require explicit consent.
    pub fn initialize_plugin_dependencies(
        &self,
        id: &str,
        environment: &BTreeMap<String, String>,
        personal_confirmed: bool,
    ) -> Result<bool> {
        let plugin = self
            .load_plugins_in_scope()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| CoreError::not_found(format!("plugin {id}")))?;
        let allowed_root = match plugin.origin {
            PluginOrigin::BuiltIn => &self.roots.builtin,
            PluginOrigin::Personal if personal_confirmed => &self.roots.personal,
            _ => {
                return Err(CoreError::invalid(
                    "plugin dependency installation not authorized",
                ))
            }
        };
        if !self.is_plugin_enabled(id)?
            || has_fatal_plugin_errors(&plugin)
            || resolve_existing_within(allowed_root, &plugin.root.join("runtime.zip")).is_err()
        {
            return Err(CoreError::invalid("plugin is disabled or unavailable"));
        }
        let inspection = runtime_payload_inspection(&plugin.root);
        if inspection.node_inputs.is_none() || !inspection.errors.is_empty() {
            return Err(CoreError::invalid(
                "plugin does not declare installable Node dependencies",
            ));
        }
        let data = self.data_root.join(sanitize_file_name(id));
        if !inspection.dependencies_pending(&data) {
            return Ok(false);
        }
        let node = environment
            .get("DEEPAGENT_NODE")
            .map(Path::new)
            .filter(|p| p.is_absolute() && p.is_file())
            .ok_or_else(|| CoreError::other("请先安装 Node.js"))?;
        let npm = npm_cli(node, environment)
            .ok_or_else(|| CoreError::other("当前 Node.js 缺少 npm（未找到 npm-cli.js）"))?;
        std::fs::create_dir_all(&data).map_err(|e| CoreError::Persistence(e.to_string()))?;
        // Extract a clean copy. npm ci may delete node_modules or leave an
        // incomplete tree on failure, so it must never run in the live runtime.
        let stage = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&data)
            .map_err(|e| CoreError::Persistence(e.to_string()))?;
        prepare_runtime_payload(&plugin.root, stage.path())?;
        let root = stage.path().join("runtime");
        if !inspection.inputs_match(&root) {
            return Err(CoreError::invalid("plugin changed during initialization"));
        }
        let lock = crate::runtime_payload::acquire_lock(&data, &Default::default())?;
        if !inspection.dependencies_pending(&data) {
            return Ok(false);
        }
        tracing::info!(plugin_id = id, "installing plugin dependencies");
        let output = background_command(node)
            .arg(npm)
            // npm's default Windows junctions for local dependencies would
            // point back into the staging directory after activation.
            .args([
                "ci",
                "--install-links",
                "--omit=dev",
                "--no-audit",
                "--no-fund",
            ])
            .current_dir(&root)
            .envs(environment)
            .output()
            .map_err(|e| CoreError::other(format!("启动 npm 失败：{e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let code = stderr
                .lines()
                .find_map(|line| line.strip_prefix("npm error code "))
                .filter(|code| {
                    code.len() <= 40 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                })
                .unwrap_or("npm ci");
            tracing::warn!(plugin_id = id, %code, status = %output.status, "plugin dependency installation failed");
            return Err(CoreError::other(format!(
                "插件依赖安装失败（{code}，{}），请检查 npm 日志。",
                output.status
            )));
        }
        if inspection.dependencies_pending(stage.path()) {
            return Err(CoreError::other("插件依赖校验失败，缺少运行入口或安装记录"));
        }
        for entry in inspection
            .entrypoints
            .iter()
            .filter(|p| is_node_entrypoint(p))
        {
            let result = background_command(node)
                .arg("--check")
                .arg(root.join(entry))
                .envs(environment)
                .current_dir(&root)
                .output()
                .map_err(|e| CoreError::other(format!("校验插件入口失败：{e}")))?;
            if !result.status.success() {
                return Err(CoreError::other("插件入口未通过 Node.js 语法检查"));
            }
        }
        if !self.is_plugin_enabled(id)? || runtime_payload_inspection(&plugin.root) != inspection {
            return Err(CoreError::invalid("plugin changed during initialization"));
        }
        crate::runtime_payload::activate(
            &root,
            &data.join("runtime"),
            &data.join(".runtime.previous"),
        )?;
        drop(lock);
        let mut state = self.load_state()?;
        if state.health_checks.remove(id).is_some() {
            self.save_state(&state)?;
        }
        self.invalidate_plugin_caches();
        tracing::info!(plugin_id = id, "plugin dependencies ready");
        Ok(true)
    }
}

fn npm_cli(node: &Path, env: &BTreeMap<String, String>) -> Option<PathBuf> {
    let bin = node.parent()?;
    std::iter::once(bin.to_owned())
        .chain(env.get("PATH").into_iter().flat_map(std::env::split_paths))
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            [
                dir.join("node_modules/npm/bin/npm-cli.js"),
                dir.join("../lib/node_modules/npm/bin/npm-cli.js"),
                dir.join("../share/nodejs/npm/bin/npm-cli.js"),
                dir.join("npm").canonicalize().unwrap_or_default(),
            ]
        })
        .find(|p| p.ends_with("npm-cli.js") && p.is_file())
}

#[test]
fn separate_npm_prefix_is_supported_without_running_a_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let node = tmp.path().join("node/bin/node");
    assert!(npm_cli(&node, &BTreeMap::new()).is_none());
    let prefix = tmp.path().join("tools");
    let npm = prefix.join("node_modules/npm/bin/npm-cli.js");
    std::fs::create_dir_all(npm.parent().unwrap()).unwrap();
    std::fs::write(&npm, "").unwrap();
    assert_eq!(
        npm_cli(
            &node,
            &BTreeMap::from([("PATH".into(), prefix.display().to_string())])
        ),
        Some(npm)
    );
}
