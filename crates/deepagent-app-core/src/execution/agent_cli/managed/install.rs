use super::*;
impl Prepared {
    pub(super) async fn install(
        &self,
        base: &Path,
        context: &ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        let release = self
            .release
            .as_ref()
            .ok_or_else(|| CoreError::invalid("missing reviewed CLI release"))?;
        let stage = tempfile::Builder::new()
            .prefix("version-")
            .tempdir_in(base)
            .map_err(io)?;
        let installer = RuntimeService::with_registry(
            &[stage.path().to_path_buf()],
            self.host.downloader.clone(),
            vec![release.entry.clone()],
        );
        let id = release.entry.id.clone();
        let cli_id = self.request.cli_id.clone();
        let progress = self.progress.clone();
        let last = Arc::new(Mutex::new(
            std::time::Instant::now() - Duration::from_secs(1),
        ));
        let callback = Arc::new(move |downloaded, total| {
            if let Some(callback) = &progress {
                let mut time = last.lock().unwrap_or_else(|p| p.into_inner());
                if time.elapsed() >= Duration::from_millis(400) {
                    *time = std::time::Instant::now();
                    callback(AgentCliManagementProgress {
                        cli_id: cli_id.clone(),
                        phase: "downloading".into(),
                        downloaded,
                        total,
                        logs: vec![],
                    });
                }
            }
        });
        self.notify_log("downloading", Some(format!("下载来源：{}", release.source)));
        let install = installer.install(&id, callback);
        tokio::pin!(install);
        tokio::select! {biased;_ = context.cancelled()=>{let cancel=installer.cancel(&id);tokio::pin!(cancel);let _=tokio::join!(cancel,install);return Err(CoreError::other("CLI installation cancelled; previous version retained"));},result=&mut install=>{result?;}}
        self.notify_log("downloading", Some("下载与解包完成".into()));
        let artifact = release
            .entry
            .artifacts
            .get(&crate::runtime_service::Platform::current())
            .ok_or_else(|| CoreError::invalid("unsupported CLI platform"))?;
        let program = stage
            .path()
            .join(&artifact.dest_subdir)
            .join(&release.entry.probe);
        checked(&program, stage.path())?;
        self.notify("verifying_version");
        let actual = super::discovery::probe_version(
            &self.host.runtime,
            &program,
            stage.path(),
            &self.request.cli_id,
            context,
        )
        .await?;
        self.notify_log("verifying_version", Some(format!("已检测到版本：{actual}")));
        if actual != release.entry.version {
            return Err(CoreError::other(format!(
                "CLI version mismatch: expected {}, got {actual}; previous version retained",
                release.entry.version
            )));
        }
        self.notify(
            if super::super::catalog()?
                .iter()
                .any(|entry| entry.id == self.request.cli_id && entry.protocol == "command")
            {
                "verifying_command"
            } else {
                "verifying_protocol"
            },
        );
        let verification = tempfile::Builder::new()
            .prefix(".verification-")
            .tempdir_in(stage.path())
            .map_err(io)?;
        LocalAgentCliBackend::new(self.host.runtime.clone())
            .verify(
                &self.request.cli_id,
                program.clone(),
                verification.path().to_path_buf(),
                context.clone(),
            )
            .await?;
        verification.close().map_err(io)?;
        if context.is_cancelled() {
            return Err(CoreError::other(
                "CLI installation cancelled before publish",
            ));
        }
        self.notify("publishing");
        let relative = program
            .strip_prefix(&self.host.root)
            .map_err(|_| CoreError::invalid("CLI install outside data root"))?
            .to_string_lossy()
            .into_owned();
        let directory = stage
            .path()
            .strip_prefix(&self.host.root)
            .map_err(|_| CoreError::invalid("CLI directory outside data root"))?
            .to_string_lossy()
            .into_owned();
        let hash = crate::runtime_service::sha256_file(&program)?;
        self.notify_log("publishing", Some(format!("程序校验：SHA-256 {hash}")));
        let mut sidecars = vec![directory];
        if let Some(previous) = &self.previous {
            sidecars.extend(previous.sidecars.clone());
        }
        sidecars.sort();
        sidecars.dedup();
        self.host.ledger().record(LedgerEntry {
            id: ledger_id(&self.request.cli_id),
            kind: InstallKind::Runtime,
            version: Some(actual.clone()),
            source: InstallSource {
                kind: InstallSourceKind::Registry,
                spec: release.source.clone(),
            },
            path: relative,
            sidecars,
            sha256: Some(hash),
            installed_at: timestamp().to_string(),
            last_updated: None,
        })?;
        // The ledger owns the verified directory now. A failed DB projection can
        // recover it on the next explicit/startup discovery.
        let _owned = stage.keep();
        Ok(AgentCliManagementOutcome {
            installed: vec![AgentCliInstallation {
                cli_id: self.request.cli_id.clone(),
                path: program.to_string_lossy().into_owned(),
                version: Some(actual),
                source: "managed".into(),
                probe_status: "detected".into(),
                checked_at: timestamp(),
            }],
            notes: release.warnings.clone(),
            ..Default::default()
        })
    }
}
