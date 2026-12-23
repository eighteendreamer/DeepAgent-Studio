//! Desktop network projection and credential persistence. Transport and process
//! ownership live in the shared SDK; secrets reuse the host's encrypted store.
use super::*;
use deepagent_workspace::git_sdk::{network as sdk, GitRepository};
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicBool;
#[path = "network/pull.rs"]
mod pull;
#[path = "network/push.rs"]
mod push;

impl GitService {
    /// A host must install `network_worker_entry` before opting in. Legacy
    /// hosts keep their old path rather than accidentally relaunching a UI.
    pub fn with_native_git_network(mut self) -> Self {
        self.native_git_network = true;
        self
    }

    pub fn with_git_credentials(
        mut self,
        store: Arc<dyn crate::secret_store::SecretStore>,
    ) -> Self {
        self.git_secrets = Some(store);
        self
    }

    /// Backend management seam. No plaintext credential is written to Git
    /// configuration, command-line arguments, documents or operation results.
    pub fn set_http_credential(
        &self,
        path: &str,
        remote: &str,
        username: &str,
        password: &str,
    ) -> Result<()> {
        let (key, endpoint) = credential_scope(path, remote)?;
        self.store_http_credential(&key, endpoint, username, password)
    }

    fn store_http_credential(
        &self,
        key: &str,
        endpoint: String,
        username: &str,
        password: &str,
    ) -> Result<()> {
        if username.is_empty() || password.is_empty() || username.len() + password.len() > 16 * 1024
        {
            return Err(deepagent_core::CoreError::other(
                "invalid Git HTTP credential",
            ));
        }
        let credential = sdk::HttpCredential::new(endpoint, username.into(), password.into());
        let value = serde_json::to_string(&credential)
            .map_err(|_| deepagent_core::CoreError::other("cannot encode Git HTTP credential"))?;
        self.git_secrets
            .as_ref()
            .ok_or_else(|| {
                deepagent_core::CoreError::other("Git credential storage is unavailable")
            })?
            .set(key, &value)
    }

    pub fn clear_http_credential(&self, path: &str, remote: &str) -> Result<()> {
        let (key, _) = credential_scope(path, remote)?;
        self.git_secrets
            .as_ref()
            .ok_or_else(|| {
                deepagent_core::CoreError::other("Git credential storage is unavailable")
            })?
            .delete(&key)
    }

    pub(super) fn fetch_native_or_compat(
        &self,
        path: &str,
        all: bool,
    ) -> Result<GitOperationResultDto> {
        let started = Instant::now();
        let command = if all {
            "git fetch --all --prune"
        } else {
            "git fetch --prune"
        };
        if !self.native_git_network {
            return Ok(compat_fetch(path, all, command, GIT_COMMAND_TIMEOUT));
        }
        let plan = match sdk::fetch_plan(Path::new(path), all) {
            Ok(plan) => plan,
            Err(error) => return Ok(operation_failure(command, &error)),
        };
        if plan.requires_cli {
            tracing::info!("Git fetch uses optional CLI compatibility for an unmigrated transport");
            return Ok(compat_fetch(
                path,
                all,
                command,
                GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()),
            ));
        }
        let project_path = Path::new(path).canonicalize().map_err(|e| {
            deepagent_core::CoreError::other(format!("Git fetch project path: {e}"))
        })?;
        let mut request = sdk::FetchRequest::new(project_path, all);
        self.load_fetch_credentials(path, &plan, &mut request)?;
        let result =
            sdk::NetworkWorker::current(GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()))
                .and_then(|worker| worker.fetch(&request, &AtomicBool::new(false)));
        Ok(match result {
            Ok(result) => GitOperationResultDto {
                ok: true,
                command: command.into(),
                stdout: format!("Fetched {} remote(s) with Git SDK.\n", result.fetched),
                stderr: String::new(),
            },
            Err(sdk::NetworkError::AuthenticationRequired) if request.credentials.is_empty() => {
                // Preserve an existing external credential-manager setup. This
                // is optional compatibility, never an anonymous-fetch dependency
                // and never a retry of rejected managed credentials.
                tracing::info!("Git fetch requires authentication; trying optional Git CLI credential compatibility");
                let mut result = compat_fetch(
                    path,
                    all,
                    command,
                    GIT_COMMAND_TIMEOUT.saturating_sub(started.elapsed()),
                );
                if !result.ok {
                    result.stderr = format!("Git authentication is required. Configure credentials in Git settings or use an optional Git CLI credential setup.\n{}", result.stderr);
                }
                result
            }
            Err(error) => operation_failure(command, &error.to_string()),
        })
    }

    fn load_fetch_credentials(
        &self,
        path: &str,
        plan: &sdk::FetchPlan,
        request: &mut sdk::FetchRequest,
    ) -> Result<()> {
        let Some(store) = &self.git_secrets else {
            return Ok(());
        };
        for target in &plan.targets {
            let key = credential_key(path, &target.name, &target.endpoint)?;
            if let Some(value) = store.get(&key)? {
                let credential = serde_json::from_str(&value).map_err(|_| {
                    deepagent_core::CoreError::other("stored Git credential is invalid")
                })?;
                request.credentials.insert(target.name.clone(), credential);
            }
        }
        Ok(())
    }
}

fn compat_fetch(path: &str, all: bool, command: &str, timeout: Duration) -> GitOperationResultDto {
    if timeout.is_zero() {
        return operation_failure(command, "Git fetch timed out");
    }
    let Some(root) = repo_root(path) else {
        return operation_failure(command, "not a git repository");
    };
    let mut args = vec!["fetch".to_owned()];
    if all {
        args.push("--all".to_owned());
    }
    args.push("--prune".to_owned());
    run_git_operation_timed(&root, args, timeout)
}

fn credential_scope(path: &str, remote: &str) -> Result<(String, String)> {
    let plan = sdk::fetch_plan(Path::new(path), true).map_err(reads::sdk_error)?;
    let target = plan
        .targets
        .into_iter()
        .find(|target| target.name == remote)
        .ok_or_else(|| {
            deepagent_core::CoreError::other("Git remote is not configured for fetching")
        })?;
    if !(target.endpoint.starts_with("https://") || target.endpoint.starts_with("http://")) {
        return Err(deepagent_core::CoreError::other(
            "Git HTTP credentials require an HTTP(S) remote",
        ));
    }
    Ok((
        credential_key(path, remote, &target.endpoint)?,
        target.endpoint,
    ))
}

pub(super) fn credential_key(path: &str, remote: &str, endpoint: &str) -> Result<String> {
    let repo = GitRepository::discover(Path::new(path))
        .map_err(reads::sdk_error)?
        .ok_or_else(|| deepagent_core::CoreError::other("not a Git repository"))?;
    let common = repo.common_dir().canonicalize().map_err(|e| {
        deepagent_core::CoreError::other(format!("Git credential repository scope: {e}"))
    })?;
    let mut hash = Sha256::new();
    for part in [common.to_string_lossy().as_ref(), remote, endpoint] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    Ok(format!("git_http_v1_{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::{MemorySecretStore, SecretStore, SqliteSecretStore};

    #[test]
    fn git_http_credentials_are_scoped_and_survive_encrypted_database_reopen() {
        let root = tempfile::tempdir().unwrap();
        deepagent_workspace::git_sdk::ensure_repository(root.path()).unwrap();
        let path = root.path().to_str().unwrap();
        // Fixture-only config writes, never real user configuration.
        let config = root.path().join(".git/config");
        let original = fs::read_to_string(&config).unwrap();
        let configure = |url: &str| {
            fs::write(&config, format!("{original}\n[remote \"origin\"]\nurl = {url}\nfetch = +refs/heads/*:refs/remotes/origin/*\n")).unwrap()
        };
        configure("https://example.invalid/one.git");
        let db_path = root.path().join("credentials.db");
        let wrapping = Arc::new(MemorySecretStore::default());
        let store = Arc::new(SqliteSecretStore::new(
            Arc::new(deepagent_persistence::Database::open(&db_path).unwrap()),
            wrapping.clone(),
        ));
        let projects = Arc::new(ProjectService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        )));
        let service = GitService::new(projects.clone()).with_git_credentials(store.clone());
        service
            .set_http_credential(path, "origin", "fixture", "private-token")
            .unwrap();
        let (key, _) = credential_scope(path, "origin").unwrap();
        assert!(store.get(&key).unwrap().unwrap().contains("private-token"));
        assert!(!fs::read_to_string(&config)
            .unwrap()
            .contains("private-token"));
        configure("https://example.invalid/two.git");
        assert!(store
            .get(&credential_scope(path, "origin").unwrap().0)
            .unwrap()
            .is_none());
        configure("https://example.invalid/one.git");
        drop(service);
        drop(store);
        assert!(!fs::read(&db_path)
            .unwrap()
            .windows(b"private-token".len())
            .any(|w| w == b"private-token"));
        let store = Arc::new(SqliteSecretStore::new(
            Arc::new(deepagent_persistence::Database::open(&db_path).unwrap()),
            wrapping,
        ));
        let service = GitService::new(projects).with_git_credentials(store.clone());
        let plan = sdk::fetch_plan(root.path(), false).unwrap();
        let mut request = sdk::FetchRequest::new(root.path().into(), false);
        service
            .load_fetch_credentials(path, &plan, &mut request)
            .unwrap();
        assert_eq!(request.credentials.len(), 1);
        service.clear_http_credential(path, "origin").unwrap();
        assert!(store.get(&key).unwrap().is_none());
    }
}
