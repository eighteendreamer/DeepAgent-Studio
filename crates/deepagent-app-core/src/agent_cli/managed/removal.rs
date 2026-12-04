use super::*;
impl LocalAgentCliManagementBackend {
    pub(super) fn prepare_removal(
        &self,
        request: AgentCliManagementRequest,
        installations: Vec<AgentCliInstallation>,
        previous: Option<LedgerEntry>,
    ) -> Result<Box<dyn AgentCliPreparedManagement>> {
        let mut preview = AgentCliManagementPreview {
            cli_id: request.cli_id.clone(),
            operation: request.operation,
            ..Default::default()
        };
        if catalog()?
            .iter()
            .any(|entry| entry.id == request.cli_id && entry.protocol == "command")
        {
            preview.warnings.push(
                "仅清理已确认的程序安装；保留邮箱、OAuth、云盘及其他用户配置，不删除系统凭据库"
                    .into(),
            );
            if request.remove_scope == AgentCliRemoveScope::Full {
                preview
                    .blockers
                    .push("此命令型 CLI 尚未验证用户数据删除边界，请选择保留数据卸载".into());
            }
        }
        let mut targets = vec![];
        let mut npm = None;
        let mut external_program = None;
        let mut extra_preserved = vec![];
        let chosen = request.installation_id.as_ref();
        let own_path = previous
            .as_ref()
            .map(|e| e.absolute_path(&self.root))
            .transpose()?;
        let owned = own_path
            .as_ref()
            .is_some_and(|p| chosen.is_none_or(|s| Path::new(s) == p));
        if !owned {
            let selected = installations
                .iter()
                .find(|row| chosen.is_some_and(|path| path == &row.path));
            if let Some(row) = selected {
                if let Some((paths, manager)) =
                    external::targets(self, &request.cli_id, Path::new(&row.path))?
                {
                    targets = paths;
                    npm = manager;
                    external_program = Some(PathBuf::from(&row.path));
                    preview.version = row.version.clone();
                    preview.source = Some(
                        if npm.is_some() {
                            "npm global"
                        } else {
                            "official native location"
                        }
                        .into(),
                    );
                } else {
                    preview.blockers.push(
                        "此实例的安装来源或删除边界未能确认，请使用原安装器卸载后刷新".into(),
                    );
                }
            } else {
                preview.blockers.push("请选择一个有效的安装实例".into());
            }
        } else if let Some(entry) = &previous {
            let base = self.base(&request.cli_id);
            let paths = std::iter::once(entry.absolute_path(&self.root)?)
                .chain(entry.sidecar_paths(&self.root)?);
            // Sidecars own complete version directories. Remove these once,
            // not a child executable followed by an overlapping directory.
            let mut selected: Vec<PathBuf> = paths.collect();
            selected.sort_by_key(|path| path.components().count());
            let mut roots: Vec<PathBuf> = vec![];
            for path in selected {
                if !roots.iter().any(|root| path.starts_with(root)) {
                    roots.push(path);
                }
            }
            for path in roots {
                targets.push(Target::new(
                    path,
                    base.clone(),
                    false,
                    true,
                    "managed_program",
                )?);
            }
            preview.version = entry.version.clone();
            preview.source = Some(entry.source.spec.clone());
        }
        // These are shared home directories documented by upstream installers.
        // Other/custom roots are not guessed or recursively scanned.
        let data: &[&str] = match request.cli_id.as_str() {
            "codex" => &[".codex"],
            "claude-code" => &[".claude", ".claude.json"],
            "gemini" => &[".gemini"],
            "qwen-code" => &[".qwen"],
            "grok-build" => &[".grok"],
            "kimi-code" => &[".kimi-code"],
            "mimo-code" => &[".mimocode", ".config/mimocode", "AppData/Local/mimocode"],
            _ => &[],
        };
        let override_key = match request.cli_id.as_str() {
            "codex" => Some("CODEX_HOME"),
            "claude-code" => Some("CLAUDE_CONFIG_DIR"),
            "gemini" => Some("GEMINI_CLI_HOME"),
            "qwen-code" => Some("QWEN_HOME"),
            "kimi-code" => Some("KIMI_CODE_HOME"),
            "mimo-code" => Some("MIMOCODE_HOME"),
            _ => None,
        };
        if let Some((key, value)) = override_key.and_then(|key| {
            std::env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(|value| (key, value))
        }) {
            let path = PathBuf::from(value);
            if !data.iter().any(|relative| self.home.join(relative) == path) {
                extra_preserved.push(path.to_string_lossy().into_owned());
                preview.warnings.push(format!(
                    "检测到 {key} 自定义数据目录，保留该目录并交由用户单独清理：{}",
                    path.display()
                ));
            }
        }
        for relative in data {
            let path = self.home.join(relative);
            if path.exists() {
                let selected = request.remove_scope == AgentCliRemoveScope::Full
                    && request.include_shared_data;
                // Home-level CLI data can also contain externally installed binaries.
                if selected
                    && installations.iter().any(|row| {
                        row.source != "managed"
                            && Some(Path::new(&row.path)) != external_program.as_deref()
                            && Path::new(&row.path).starts_with(&path)
                    })
                {
                    preview.blockers.push(format!(
                        "{} 包含其他安装实例，不能作为用户数据整体删除",
                        path.display()
                    ));
                }
                // Never erase the currently running Codex host's own state.
                if selected && request.cli_id == "codex" {
                    preview.blockers.push("Codex 数据目录可能被当前桌面宿主使用；请退出相关应用后通过官方方式清理共享数据".into());
                }
                targets.push(Target::new(
                    path,
                    self.home.clone(),
                    true,
                    selected,
                    "user_data",
                )?);
            }
        }
        preview.items = targets.iter().map(Target::item).collect();
        preview
            .items
            .extend(extra_preserved.iter().map(|path| AgentCliManagementItem {
                path: path.clone(),
                kind: "custom_user_data".into(),
                shared: true,
                selected: false,
            }));
        if request.remove_scope == AgentCliRemoveScope::Full {
            preview.warnings.push("完全卸载仅删除下面已识别并勾选的路径；共享配置、登录和历史需单独选择，未知自定义路径不会被猜测删除".into());
        }
        Ok(Box::new(Prepared {
            host: self.clone(),
            request,
            preview,
            release: None,
            previous,
            targets,
            progress: None,
            npm,
            external_program,
            extra_preserved,
        }))
    }
}

impl Prepared {
    pub(super) async fn remove(
        &self,
        context: &ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        for target in &self.targets {
            checked(&target.path, &target.root)?;
            if target.before != fingerprint(&target.path)? {
                return Err(CoreError::invalid(
                    "CLI deletion preview is stale; preview again",
                ));
            }
        }
        self.notify("removing");
        let mut out = AgentCliManagementOutcome::default();
        out.preserved.extend(self.extra_preserved.clone());
        if let Some(npm) = &self.npm {
            if let Err(error) = npm.apply(&self.host, context).await {
                out.failed.push(error.to_string());
            }
        }
        for target in &self.targets {
            let name = target.path.to_string_lossy().into_owned();
            if !target.selected {
                out.preserved.push(name);
                continue;
            }
            if context.is_cancelled() {
                out.failed.push(format!("cancelled: {name}"));
                continue;
            }
            checked(&target.path, &target.root)?;
            if target.kind == "npm_program" {
                if target.path.exists() {
                    out.failed.push(format!("package manager left: {name}"));
                } else {
                    out.removed.push(name);
                }
                continue;
            }
            let result = if target.path.is_dir() {
                std::fs::remove_dir_all(&target.path)
            } else if target.path.exists() {
                std::fs::remove_file(&target.path)
            } else {
                Ok(())
            };
            match result {
                Ok(()) if !target.path.exists() => out.removed.push(name),
                Ok(()) => out.failed.push(format!("still exists: {name}")),
                Err(e) => out.failed.push(format!("{name}: {e}")),
            }
        }
        if self
            .targets
            .iter()
            .filter(|t| !t.shared && t.selected)
            .all(|t| !t.path.exists())
            && out.failed.is_empty()
        {
            if let Some(program) = &self.external_program {
                out.removed_paths
                    .push(program.to_string_lossy().into_owned());
            } else if let Some(previous) = &self.previous {
                self.host
                    .ledger()
                    .forget(InstallKind::Runtime, &previous.id)?;
                out.removed_paths.push(
                    previous
                        .absolute_path(&self.host.root)?
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        Ok(out)
    }
}
