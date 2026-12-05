use super::*;

impl GitService {
    pub(in crate::git_service) fn pull_native_or_compat(
        &self,
        root: &Path,
    ) -> Result<GitOperationResultDto> {
        const COMMAND: &str = "git pull --ff-only";
        let started = Instant::now();
        let compatibility = |timeout: Duration| {
            if timeout.is_zero() {
                operation_failure(
                    COMMAND,
                    "Git pull timed out before starting compatibility operation",
                )
            } else {
                run_git_operation_timed(root, vec!["pull".into(), "--ff-only".into()], timeout)
            }
        };
        if !self.native_git_network {
            return Ok(compatibility(GIT_COMMAND_TIMEOUT));
        }
        let plan = match sdk::fetch_plan(root, false) {
            Ok(plan) => plan,
            Err(error) => return Ok(operation_failure(COMMAND, &error.to_string())),
        };
        if plan.requires_cli {
            tracing::info!("Git pull uses optional CLI compatibility for an unmigrated transport");
            return Ok(compatibility(
                GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()),
            ));
        }
        let pull = match sdk::FastForwardPull::prepare(root) {
            Ok(pull) => pull,
            Err(error) => return Ok(operation_failure(COMMAND, &error.to_string())),
        };
        let mut request = match pull.fetch_request() {
            Ok(request) => request,
            Err(error) => return Ok(operation_failure(COMMAND, &error.to_string())),
        };
        self.load_fetch_credentials(&root.to_string_lossy(), &plan, &mut request)?;
        let fetch =
            sdk::NetworkWorker::current(GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()))
                .and_then(|worker| worker.fetch(&request, &AtomicBool::new(false)));
        match fetch {
            Ok(_) => {}
            Err(sdk::NetworkError::AuthenticationRequired) if request.credentials.is_empty() => {
                // Only an authentication failure before local checkout may use
                // the existing credential manager. No local apply is retried.
                tracing::info!("Git pull requires authentication; trying optional Git CLI credential compatibility");
                if let Err(error) = pull.fetch_request() {
                    return Ok(operation_failure(COMMAND, &error.to_string()));
                }
                let mut result =
                    compatibility(GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()));
                if !result.ok {
                    result.stderr = format!("Git authentication is required. Configure credentials in Git settings or use an optional Git CLI credential setup.\n{}", result.stderr);
                }
                return Ok(result);
            }
            Err(error) => return Ok(operation_failure(COMMAND, &error.to_string())),
        }
        if started.elapsed() >= GIT_COMMAND_TIMEOUT {
            return Ok(operation_failure(
                COMMAND,
                "Git pull network deadline reached; local branch and files were not updated",
            ));
        }
        // Already on Tauri's blocking executor. Once local checkout starts it
        // must finish/report its own failure, never be killed by network timeout.
        Ok(match pull.apply() {
            Ok(result) => GitOperationResultDto {
                ok: true,
                command: COMMAND.into(),
                stdout: if result.updated {
                    format!("Fast-forwarded to {} with Git SDK.\n", result.commit)
                } else {
                    "Already up to date (Git SDK).\n".into()
                },
                stderr: String::new(),
            },
            Err(error) => operation_failure(COMMAND, &error.to_string()),
        })
    }
}
