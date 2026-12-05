//! Shared authentication and endpoint policy. Never invokes credential helpers.
use super::{HttpCredential, NetworkError};
use git2::{Cred, CredentialType, Error, RemoteCallbacks};
use std::cell::Cell;
use url::Url;

pub(super) struct Authentication<'a> {
    endpoint: &'a str,
    credential: Option<&'a HttpCredential>,
    requested: Cell<bool>,
}

impl<'a> Authentication<'a> {
    pub(super) fn new(
        endpoint: &'a str,
        credential: Option<&'a HttpCredential>,
    ) -> Result<Self, NetworkError> {
        if credential.is_some_and(|c| c.endpoint != endpoint) {
            return Err("Git credential endpoint changed; authentication refused".into());
        }
        Ok(Self {
            endpoint,
            credential,
            requested: Cell::new(false),
        })
    }

    pub(super) fn callbacks(&self) -> RemoteCallbacks<'_> {
        let mut attempts = 0;
        let mut callbacks = RemoteCallbacks::new();
        callbacks.credentials(move |target, _, allowed| {
            self.requested.set(true);
            attempts += 1;
            if target != self.endpoint || attempts > 3 {
                return Err(Error::from_str(
                    "Git authentication scope or retry limit exceeded",
                ));
            }
            let credential = self
                .credential
                .ok_or_else(|| Error::from_str("Git authentication required"))?;
            if !allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
                return Err(Error::from_str("Git authentication type is not supported"));
            }
            Cred::userpass_plaintext(&credential.username, &credential.password)
        });
        callbacks
    }

    pub(super) fn error(&self, operation: &str, error: Error) -> NetworkError {
        if self.credential.is_none() && self.requested.get() {
            NetworkError::AuthenticationRequired
        } else {
            NetworkError::Failed(format!(
                "Git SDK {operation} failed ({:?}/{:?}); check remote access and authentication",
                error.class(),
                error.code()
            ))
        }
    }
}

pub(super) fn endpoint(value: &str) -> Result<bool, String> {
    if std::path::Path::new(value).is_absolute() {
        return Ok(true);
    }
    if !value.contains("://") {
        return Ok(!value.contains(':'));
    }
    let url = Url::parse(value).map_err(|_| "invalid Git remote URL")?;
    if url.password().is_some() || (url.scheme() != "ssh" && !url.username().is_empty()) {
        return Err("embedded credentials in Git URLs are not allowed".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Git URL queries and fragments are not supported".into());
    }
    match url.scheme() {
        "https" | "file" => Ok(true),
        "ssh" | "git" => Ok(false),
        "http" if matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")) => Ok(true),
        _ => Err("unsupported Git transport; use HTTPS or a local path".into()),
    }
}

pub(super) fn local_error(error: Error) -> String {
    format!(
        "Git SDK repository operation failed ({:?}/{:?})",
        error.class(),
        error.code()
    )
}
