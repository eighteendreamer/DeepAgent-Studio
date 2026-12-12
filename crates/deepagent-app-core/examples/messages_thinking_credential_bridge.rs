//! Launch the Python Messages probe with credentials resolved from the OS keychain.
use std::sync::Arc;

use deepagent_app_core::secret_store::SecretStore;
use deepagent_app_core::{data_root, KeychainStore, SqliteSecretStore, KEYCHAIN_SERVICE};
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::Database;

struct ReadOnlyKeychain(KeychainStore);
impl SecretStore for ReadOnlyKeychain {
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.0.get(name)
    }

    fn set(&self, _: &str, _: &str) -> Result<()> {
        Err(CoreError::other("read-only diagnostic keychain"))
    }

    fn delete(&self, _: &str) -> Result<()> {
        Err(CoreError::other("read-only diagnostic keychain"))
    }
}

fn argument(prefix: &str) -> Option<String> {
    std::env::args().find_map(|arg| arg.strip_prefix(prefix).map(str::to_owned))
}

#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let provider_id = argument("--provider=").ok_or("provider id required")?;
    let model = argument("--model=").ok_or("model id required")?;
    let script = argument("--script=").ok_or("probe script path required")?;
    let root = tempfile::tempdir()?;
    let snapshot_path = root.path().join("messages-probe.db");
    let live = rusqlite::Connection::open_with_flags(
        data_root::resolve_database_path()?,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    live.execute("VACUUM INTO ?1", [snapshot_path.to_string_lossy().as_ref()])?;
    drop(live);

    let db = Arc::new(Database::open(snapshot_path)?);
    let (provider, selected_model) = db
        .harness_model_route(&provider_id, &model)?
        .ok_or("configured model route not found")?;
    if !selected_model.active || provider.protocol != "messages" {
        return Err("probe requires a configured Messages provider and active model".into());
    }
    println!(
        "{}",
        serde_json::json!({
            "providerId": provider.id,
            "providerEnabled": provider.enabled,
            "model": selected_model.model_name,
            "protocol": provider.protocol,
            "baseHost": reqwest::Url::parse(&provider.model_url).ok().and_then(|url| url.host_str().map(str::to_owned))
        })
    );
    let secrets = SqliteSecretStore::new(
        db,
        Arc::new(ReadOnlyKeychain(KeychainStore::new(KEYCHAIN_SERVICE))),
    );
    let api_key = secrets
        .get(&provider.api_key_ref)?
        .filter(|key| !key.trim().is_empty())
        .ok_or("Messages provider API key is missing")?;

    let mut command = std::process::Command::new("python");
    command
        .arg(script)
        .arg(format!("--base-url={}", provider.model_url))
        .arg(format!("--model={model}"))
        .env("DEEPAGENT_MESSAGES_PROBE_KEY", api_key);
    for case in std::env::args()
        .filter_map(|arg| arg.strip_prefix("--case=").map(str::to_owned))
    {
        command.arg("--case").arg(case);
    }
    if let Some(timeout) = argument("--timeout-seconds=") {
        command.arg(format!("--timeout-seconds={timeout}"));
    }
    let status = command.status()?;
    if !status.success() {
        return Err(format!("Python probe exited with {status}").into());
    }
    Ok(())
}
