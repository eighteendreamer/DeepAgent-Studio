use super::*;
use deepagent_workspace::git_sdk::{network as sdk, GitRepository};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct GitEndpointDto {
    pub direction: String,
    pub endpoint: String,
    pub configured: bool,
    pub kind: String,
    pub username: String,
    pub private_key: Option<String>,
    pub fingerprint: Option<String>,
}
#[derive(Serialize)]
pub struct GitRemoteSettingsDto {
    pub name: String,
    pub endpoints: Vec<GitEndpointDto>,
}
#[derive(Serialize)]
pub struct GitConnectionSettingsDto {
    pub path: String,
    pub name: String,
    pub email: String,
    pub remotes: Vec<GitRemoteSettingsDto>,
}

// Never derive Debug: a request can contain a token/passphrase.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitCredentialUpdateDto {
    pub remote: String,
    pub direction: String,
    pub kind: String,
    pub username: String,
    pub private_key: Option<String>,
    pub fingerprint: Option<String>,
    pub secret: Option<String>,
}

impl GitService {
    pub fn initialize_repository(&self, path: &str) -> Result<()> {
        deepagent_workspace::git_sdk::ensure_repository(Path::new(path)).map_err(reads::sdk_error)
    }
    pub fn connection_settings(&self, path: &str) -> Result<GitConnectionSettingsDto> {
        let repo = repository(path)?;
        let config = repo.connection_config().map_err(reads::sdk_error)?;
        let mut remotes = Vec::new();
        for remote in config.remotes {
            let mut endpoints = Vec::new();
            for (direction, endpoint) in [("fetch", remote.fetch_url), ("push", remote.push_url)] {
                // Refuse embedded credentials instead of projecting them into UI.
                let safe = safe_endpoint(&endpoint);
                let credential = self.read_git_credential(path, &remote.name, &endpoint)?;
                let configured = credential.is_some();
                let kind = credential.as_ref().map(|c| c.kind()).unwrap_or(
                    if endpoint.starts_with("https:") || endpoint.starts_with("http:") {
                        "https"
                    } else {
                        "ssh_agent"
                    },
                );
                endpoints.push(GitEndpointDto {
                    direction: direction.into(),
                    endpoint: safe,
                    configured,
                    kind: kind.into(),
                    username: credential
                        .as_ref()
                        .map(|c| c.username().to_owned())
                        .unwrap_or_else(|| "git".into()),
                    private_key: credential
                        .as_ref()
                        .and_then(|c| c.private_key())
                        .map(|p| p.to_string_lossy().into()),
                    fingerprint: credential
                        .as_ref()
                        .and_then(|c| c.fingerprint())
                        .map(str::to_owned),
                });
            }
            remotes.push(GitRemoteSettingsDto {
                name: remote.name,
                endpoints,
            });
        }
        Ok(GitConnectionSettingsDto {
            path: repo.root().to_string_lossy().into(),
            name: config.name,
            email: config.email,
            remotes,
        })
    }
    pub fn set_repository_identity(&self, path: &str, name: &str, email: &str) -> Result<()> {
        repository(path)?
            .set_identity(name, email)
            .map_err(reads::sdk_error)
    }
    pub fn update_git_credential(&self, path: &str, request: GitCredentialUpdateDto) -> Result<()> {
        let endpoint = endpoint_for(path, &request.remote, &request.direction)?;
        if safe_endpoint(&endpoint) != endpoint {
            return Err(deepagent_core::CoreError::other("remove embedded credentials/query from remote URL before configuring authentication"));
        }
        let previous = self.read_git_credential(path, &request.remote, &endpoint)?;
        let credential = sdk::RemoteCredential::reconfigure(
            previous.as_ref(),
            endpoint.clone(),
            &request.kind,
            request.username,
            request
                .private_key
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            request.fingerprint,
            request.secret,
        )
        .map_err(|e| deepagent_core::CoreError::other(e.to_string()))?;
        let key = super::network::credential_key(path, &request.remote, &endpoint)?;
        self.git_secrets
            .as_ref()
            .ok_or_else(|| {
                deepagent_core::CoreError::other("Git credential storage is unavailable")
            })?
            .set(
                &key,
                &serde_json::to_string(&credential).map_err(|_| {
                    deepagent_core::CoreError::other("cannot encode Git credential")
                })?,
            )
    }
    pub fn remove_git_credential(&self, path: &str, remote: &str, direction: &str) -> Result<()> {
        let endpoint = endpoint_for(path, remote, direction)?;
        let key = super::network::credential_key(path, remote, &endpoint)?;
        self.git_secrets
            .as_ref()
            .ok_or_else(|| {
                deepagent_core::CoreError::other("Git credential storage is unavailable")
            })?
            .delete(&key)
    }
    pub fn inspect_git_ssh_host(
        &self,
        path: &str,
        remote: &str,
        direction: &str,
    ) -> Result<sdk::SshHostInfo> {
        let request = sdk::SshHostRequest::new(
            repository(path)?.root(),
            endpoint_for(path, remote, direction)?,
        )
        .map_err(|e| deepagent_core::CoreError::other(e.to_string()))?;
        sdk::NetworkWorker::current(GIT_COMMAND_TIMEOUT)
            .and_then(|worker| {
                worker.ssh_host(&request, &std::sync::atomic::AtomicBool::new(false))
            })
            .map_err(|e| deepagent_core::CoreError::other(e.to_string()))
    }
    fn read_git_credential(
        &self,
        path: &str,
        remote: &str,
        endpoint: &str,
    ) -> Result<Option<sdk::RemoteCredential>> {
        let Some(store) = &self.git_secrets else {
            return Ok(None);
        };
        let key = super::network::credential_key(path, remote, endpoint)?;
        store
            .get(&key)?
            .map(|value| {
                serde_json::from_str(&value).map_err(|_| {
                    deepagent_core::CoreError::other("stored Git credential is invalid")
                })
            })
            .transpose()
    }
}

fn repository(path: &str) -> Result<GitRepository> {
    GitRepository::discover(Path::new(path))
        .map_err(reads::sdk_error)?
        .ok_or_else(|| deepagent_core::CoreError::other("not a Git repository"))
}
fn endpoint_for(path: &str, name: &str, direction: &str) -> Result<String> {
    let remote = repository(path)?
        .connection_config()
        .map_err(reads::sdk_error)?
        .remotes
        .into_iter()
        .find(|r| r.name == name)
        .ok_or_else(|| deepagent_core::CoreError::other("Git remote is not configured"))?;
    match direction {
        "fetch" => Ok(remote.fetch_url),
        "push" => Ok(remote.push_url),
        _ => Err(deepagent_core::CoreError::other(
            "invalid Git credential direction",
        )),
    }
}
fn safe_endpoint(endpoint: &str) -> String {
    sdk::display_endpoint(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::{MemorySecretStore, SqliteSecretStore};
    #[test]
    fn git_connection_settings_hide_secrets_preserve_blank_edits_and_reopen() {
        let root = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(root.path().join("repo")).unwrap();
        repo.remote("origin", "https://example.invalid/repo.git")
            .unwrap();
        repo.remote_set_pushurl("origin", Some("https://example.invalid/push.git"))
            .unwrap();
        let path = repo.workdir().unwrap().to_str().unwrap();
        let db_path = root.path().join("settings.db");
        let wrapping = Arc::new(MemorySecretStore::default());
        let projects = Arc::new(ProjectService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        )));
        let build = || {
            GitService::new(projects.clone()).with_git_credentials(Arc::new(
                SqliteSecretStore::new(
                    Arc::new(deepagent_persistence::Database::open(&db_path).unwrap()),
                    wrapping.clone(),
                ),
            ))
        };
        let request = |secret| GitCredentialUpdateDto {
            remote: "origin".into(),
            direction: "fetch".into(),
            kind: "https".into(),
            username: "fixture".into(),
            private_key: None,
            fingerprint: None,
            secret,
        };
        {
            let service = build();
            service
                .update_git_credential(path, request(Some("private-test-token".into())))
                .unwrap();
            service.update_git_credential(path, request(None)).unwrap();
            let display =
                serde_json::to_string(&service.connection_settings(path).unwrap()).unwrap();
            assert!(!display.contains("private-test-token"));
            assert!(!display.contains("password"));
            let settings = service.connection_settings(path).unwrap();
            assert!(settings.remotes[0].endpoints[0].configured);
            assert!(!settings.remotes[0].endpoints[1].configured);
        }
        let service = build();
        assert!(service.connection_settings(path).unwrap().remotes[0].endpoints[0].configured);
        repo.remote_set_url("origin", "https://example.invalid/different.git")
            .unwrap();
        assert!(!service.connection_settings(path).unwrap().remotes[0].endpoints[0].configured);
        repo.remote_set_url("origin", "https://user:secret@example.invalid/repo.git")
            .unwrap();
        let display = serde_json::to_string(&service.connection_settings(path).unwrap()).unwrap();
        assert!(!display.contains("user:secret"));
        assert!(service
            .update_git_credential(path, request(Some("token".into())))
            .is_err());
    }
}
