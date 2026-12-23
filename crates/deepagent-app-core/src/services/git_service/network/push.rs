use super::*;

impl GitService {
    /// Push credentials are scoped to pushurl, which may differ from fetch URL.
    pub fn set_push_http_credential(
        &self,
        path: &str,
        remote: &str,
        username: &str,
        password: &str,
    ) -> Result<()> {
        let (key, endpoint) = push_credential_scope(path, remote)?;
        self.store_http_credential(&key, endpoint, username, password)
    }

    pub fn clear_push_http_credential(&self, path: &str, remote: &str) -> Result<()> {
        let (key, _) = push_credential_scope(path, remote)?;
        self.git_secrets
            .as_ref()
            .ok_or_else(|| {
                deepagent_core::CoreError::other("Git credential storage is unavailable")
            })?
            .delete(&key)
    }

    pub(in crate::git_service) fn push_native_or_compat(
        &self,
        root: &Path,
        remote: &str,
        branch: &str,
    ) -> Result<GitOperationResultDto> {
        let started = Instant::now();
        let command = format!("git push {remote} HEAD:{branch}");
        let compatibility = |source: &str, timeout| {
            if timeout == Duration::ZERO {
                operation_failure(
                    &command,
                    "Git push timed out before starting compatibility operation",
                )
            } else {
                run_git_operation_timed(
                    root,
                    vec![
                        "push".into(),
                        remote.into(),
                        format!("{source}:refs/heads/{branch}"),
                    ],
                    timeout,
                )
            }
        };
        if !self.native_git_network {
            return Ok(compatibility("HEAD", GIT_COMMAND_TIMEOUT));
        }
        let plan = match sdk::push_plan(root, remote, branch) {
            Ok(plan) => plan,
            Err(error) => return Ok(operation_failure(&command, &error)),
        };
        if plan.requires_cli {
            tracing::info!("Git push uses optional CLI compatibility for an unmigrated transport");
            return Ok(compatibility(
                &plan.commit,
                GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()),
            ));
        }
        let path = root
            .canonicalize()
            .map_err(|e| deepagent_core::CoreError::other(format!("Git push project path: {e}")))?;
        let mut request = match sdk::PushRequest::new(path, remote.into(), branch.into()) {
            Ok(request) => request,
            Err(error) => return Ok(operation_failure(&command, &error.to_string())),
        };
        if let Some(store) = &self.git_secrets {
            let key = credential_key(&root.to_string_lossy(), remote, &plan.endpoint)?;
            if let Some(value) = store.get(&key)? {
                request.credential = Some(serde_json::from_str(&value).map_err(|_| {
                    deepagent_core::CoreError::other("stored Git credential is invalid")
                })?);
            }
        }
        let result =
            sdk::NetworkWorker::current(GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()))
                .and_then(|worker| worker.push(&request, &AtomicBool::new(false)));
        Ok(match result {
            Ok(result) => GitOperationResultDto {
                ok: true,
                command,
                stdout: format!("Pushed commit {} with Git SDK.\n", result.commit),
                stderr: String::new(),
            },
            Err(sdk::NetworkError::AuthenticationRequired) if request.credential.is_none() => {
                // Missing credentials abort before upload. All other errors,
                // including timeouts, must not trigger a second push attempt.
                tracing::info!("Git push requires authentication; trying optional Git CLI credential compatibility");
                let mut result = compatibility(
                    &plan.commit,
                    GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()),
                );
                if !result.ok {
                    result.stderr = format!("Git authentication is required. Configure credentials in Git settings or use an optional Git CLI credential setup.\n{}", result.stderr);
                }
                result
            }
            Err(error) => operation_failure(&command, &error.to_string()),
        })
    }
}

fn push_credential_scope(path: &str, remote: &str) -> Result<(String, String)> {
    let plan =
        sdk::push_plan(Path::new(path), remote, "credential-scope").map_err(reads::sdk_error)?;
    if !(plan.endpoint.starts_with("https://") || plan.endpoint.starts_with("http://")) {
        return Err(deepagent_core::CoreError::other(
            "Git HTTP credentials require an HTTP(S) remote",
        ));
    }
    Ok((credential_key(path, remote, &plan.endpoint)?, plan.endpoint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::{MemorySecretStore, SecretStore};

    #[test]
    fn git_push_credentials_follow_pushurl_and_remain_separate_from_fetch() {
        let root = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(root.path()).unwrap();
        let tree = repo
            .find_tree(repo.index().unwrap().write_tree().unwrap())
            .unwrap();
        let signature = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &signature, &signature, "fixture", &tree, &[])
            .unwrap();
        repo.remote("origin", "https://example.invalid/read.git")
            .unwrap();
        repo.remote_set_pushurl("origin", Some("https://example.invalid/write.git"))
            .unwrap();
        let path = root.path().to_str().unwrap();
        let store = Arc::new(MemorySecretStore::new());
        let service = GitService::new(Arc::new(ProjectService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ))))
        .with_git_credentials(store.clone());
        service
            .set_http_credential(path, "origin", "fixture", "read-secret")
            .unwrap();
        service
            .set_push_http_credential(path, "origin", "fixture", "write-secret")
            .unwrap();
        let (read_key, _) = credential_scope(path, "origin").unwrap();
        let (push_key, endpoint) = push_credential_scope(path, "origin").unwrap();
        assert_ne!(read_key, push_key);
        assert_eq!(endpoint, "https://example.invalid/write.git");
        assert!(store
            .get(&read_key)
            .unwrap()
            .unwrap()
            .contains("read-secret"));
        assert!(store
            .get(&push_key)
            .unwrap()
            .unwrap()
            .contains("write-secret"));
        repo.remote_set_pushurl("origin", Some("https://example.invalid/new.git"))
            .unwrap();
        assert!(store
            .get(&push_credential_scope(path, "origin").unwrap().0)
            .unwrap()
            .is_none());
        repo.remote_set_pushurl("origin", Some(&endpoint)).unwrap();
        service.clear_push_http_credential(path, "origin").unwrap();
        assert!(store.get(&push_key).unwrap().is_none());
        assert!(store.get(&read_key).unwrap().is_some());
        assert!(!fs::read_to_string(repo.path().join("config"))
            .unwrap()
            .contains("secret"));
    }
}
