#![allow(dead_code)]
use async_trait::async_trait;
use std::{path::PathBuf, sync::Arc};
const SSH_CONFIG_SECRET_NAME: &str = "ssh_connection_configs";

/// Encrypted SQLite persistence adapter for SSH connection metadata and
/// credentials. The legacy JSON file is imported once, then removed only
/// after the encrypted write succeeds.
pub struct SqliteSshConfigStore {
    pub secrets: Arc<dyn super::SecretStore>,
    pub legacy_path: PathBuf,
}

#[async_trait]
impl deepagent_ssh::SshConfigStore for SqliteSshConfigStore {
    fn supports_secret_storage(&self) -> bool {
        true
    }
    async fn load(&self) -> deepagent_ssh::SshResult<Vec<deepagent_ssh::SshConnectionConfig>> {
        if let Some(value) = self
            .secrets
            .get(SSH_CONFIG_SECRET_NAME)
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?
        {
            return serde_json::from_str(&value)
                .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()));
        }

        let legacy = match tokio::fs::read_to_string(&self.legacy_path).await {
            Ok(value) => value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(deepagent_ssh::SshError::Persistence(error.to_string())),
        };
        let configs: std::collections::HashMap<String, deepagent_ssh::SshConnectionConfig> =
            serde_json::from_str(&legacy)
                .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?;
        let values = configs.into_values().collect::<Vec<_>>();
        let encoded = serde_json::to_string(&values)
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?;
        self.secrets
            .set(SSH_CONFIG_SECRET_NAME, &encoded)
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?;
        tokio::fs::remove_file(&self.legacy_path)
            .await
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?;
        Ok(values)
    }

    async fn save(
        &self,
        configs: &[deepagent_ssh::SshConnectionConfig],
    ) -> deepagent_ssh::SshResult<()> {
        let encoded = serde_json::to_string(configs)
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))?;
        self.secrets
            .set(SSH_CONFIG_SECRET_NAME, &encoded)
            .map_err(|error| deepagent_ssh::SshError::Persistence(error.to_string()))
    }
}
