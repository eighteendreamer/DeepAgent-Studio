//! Opt-in checks using saved Harness/SSH configuration, never credentials in argv.
//! The original database and config files are read only; host trust is not enrolled.
use std::{sync::Arc, time::Duration};

use deepagent_app_core::{
    data_root, secret_store::ssh::SqliteSshConfigStore, secret_store::SecretStore, KeychainStore,
    SqliteSecretStore, KEYCHAIN_SERVICE,
};
use deepagent_core::{CoreError, Result};
use deepagent_persistence::Database;
use deepagent_ssh::{SshConfigStore, SshError, SshHostKeyPolicy, SshHostKeyStore, SshService};
use serde_json::json;

struct ReadOnlyKeychain(KeychainStore);
impl SecretStore for ReadOnlyKeychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.0.get(name)
    }
    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(CoreError::other("acceptance cannot write keychain"))
    }
    fn delete(&self, _: &str) -> Result<()> {
        Err(CoreError::other("acceptance cannot delete credentials"))
    }
}

fn error_kind(error: &SshError) -> &'static str {
    match error {
        SshError::Timeout(_) => "timeout",
        SshError::AuthFailed(..) => "authentication",
        SshError::CommandFailed { .. } => "remote_command",
        SshError::InvalidConfig(_) => "configuration",
        SshError::Persistence(_) => "persistence",
        _ => "connection_or_trust",
    }
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let source = data_root::UserPaths::resolve()?;
    let temp = tempfile::tempdir()?;
    let database_path = temp.path().join("acceptance.db");
    let live = rusqlite::Connection::open_with_flags(
        data_root::resolve_database_path()?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    live.execute("VACUUM INTO ?1", [database_path.to_string_lossy().as_ref()])?;
    drop(live);
    let db = Arc::new(Database::open(&database_path)?);
    let secrets: Arc<dyn SecretStore> = Arc::new(SqliteSecretStore::new(
        db.clone(),
        Arc::new(ReadOnlyKeychain(KeychainStore::new(KEYCHAIN_SERVICE))),
    ));
    for (provider, model) in db.active_harness_models()? {
        println!(
            "{}",
            json!({"kind":"configured_model","provider":provider.id,"model":model.model_name,
                "protocol":model.protocol.as_deref().unwrap_or(&provider.protocol),
                "credential_present":secrets.get(&provider.api_key_ref)?.is_some_and(|key| !key.trim().is_empty())})
        );
    }
    let legacy = temp.path().join("connections.json");
    if source.ssh.join("connections.json").is_file() {
        std::fs::copy(source.ssh.join("connections.json"), &legacy)?;
    }
    let store = Arc::new(SqliteSshConfigStore {
        secrets,
        legacy_path: legacy,
    });
    let mut configs = store.load().await?;
    configs.sort_by(|a, b| a.id.cmp(&b.id));
    // Pin only this disposable copy to strict verification. Never auto-enroll
    // an unknown host into the user's known_hosts during acceptance.
    for config in &mut configs {
        config.host_key_policy = SshHostKeyPolicy::Strict;
        if config.known_hosts_path.is_none() {
            config.known_hosts_path = Some(source.ssh.join("known_hosts").to_string_lossy().into());
        }
        if let Some(jump) = &mut config.jump {
            jump.host_key_policy = SshHostKeyPolicy::Strict;
            if jump.known_hosts_path.is_none() {
                jump.known_hosts_path =
                    Some(source.ssh.join("known_hosts").to_string_lossy().into());
            }
        }
    }
    println!(
        "{}",
        json!({"kind":"ssh_inventory","configured":configs.len()})
    );
    if !std::env::args().any(|arg| arg == "--ssh") {
        return Ok(());
    }
    store.save(&configs).await?;
    let ssh = SshService::with_config_store(temp.path().to_owned(), store)
        .with_host_key_store(Arc::new(SshHostKeyStore::new(db)));
    ssh.load().await?;
    let mut failed = configs.is_empty();
    for (index, config) in configs.iter().enumerate() {
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(Duration::from_secs(45), async {
            let handle = ssh.connect(&config.id).await?;
            // No remote file mutation, shell history or platform-specific tool dependency.
            let output = ssh
                .exec(&handle, "printf 'DEEPAGENT_SSH_ACCEPTANCE'")
                .await?;
            if output.stdout.trim() != "DEEPAGENT_SSH_ACCEPTANCE" {
                return Err(SshError::Internal("unexpected remote marker".into()));
            }
            ssh.disconnect(&config.id).await?;
            Ok::<_, SshError>(output.duration_ms)
        })
        .await;
        match result {
            Ok(Ok(command_ms)) => println!(
                "{}",
                json!({"kind":"ssh_acceptance","connection":index+1,
                "ok":true,"command_ms":command_ms,"elapsed_ms":started.elapsed().as_millis()})
            ),
            failure => {
                failed = true;
                let reason = match failure {
                    Ok(Err(error)) => error_kind(&error),
                    _ => "acceptance_deadline",
                };
                println!(
                    "{}",
                    json!({"kind":"ssh_acceptance","connection":index+1,
                    "ok":false,"error_kind":reason,"elapsed_ms":started.elapsed().as_millis()})
                );
            }
        }
    }
    ssh.shutdown().await?;
    if failed {
        return Err("saved SSH acceptance did not pass; see sanitized status".into());
    }
    Ok(())
}
