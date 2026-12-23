//! rust-analyzer's documented server-status extension. The caller's existing
//! deadline and cancellation own the wait; there is no background polling.
use super::*;
use serde::Serialize;

pub(super) enum ServerStatusNotification {}
impl note::Notification for ServerStatusNotification {
    type Params = ServerStatus;
    const METHOD: &'static str = "experimental/serverStatus";
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct ServerStatus {
    health: String,
    quiescent: bool,
}

pub(super) async fn wait(
    status: &mut tokio::sync::watch::Receiver<Option<ServerStatus>>,
) -> Result<()> {
    loop {
        if let Some(status) = status.borrow_and_update().as_ref() {
            if status.quiescent {
                return if status.health == "error" {
                    Err(CoreError::other(
                        "LSP workspace indexing failed; check the workspace build configuration",
                    ))
                } else {
                    Ok(())
                };
            }
        }
        status
            .changed()
            .await
            .map_err(|_| CoreError::other("LSP closed before workspace indexing completed"))?;
    }
}
