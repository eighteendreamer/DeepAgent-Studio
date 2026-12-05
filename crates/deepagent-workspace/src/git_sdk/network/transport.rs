//! Shared authentication and endpoint policy. Never invokes credential helpers.
use super::{HttpCredential, NetworkError};
use git2::{Cred, CredentialType, Error, RemoteCallbacks};
use std::cell::Cell;
use url::Url;

pub(super) struct Authentication<'a> {
    endpoint: &'a str,
    credential: Option<&'a HttpCredential>,
    requested: Cell<bool>,
    host_rejected: Cell<bool>,
}

impl<'a> Authentication<'a> {
    pub(super) fn new(
        endpoint: &'a str,
        credential: Option<&'a HttpCredential>,
    ) -> Result<Self, NetworkError> {
        if credential.is_some_and(|c| c.endpoint != endpoint) {
            return Err("Git credential endpoint changed; authentication refused".into());
        }
        if let Some(c) = credential {
            if let Some(ssh) = &c.ssh {
                super::ssh::validate(
                    endpoint,
                    &c.username,
                    ssh.private_key.as_deref(),
                    &ssh.fingerprint,
                )?;
            } else if super::ssh::is_ssh(endpoint) {
                return Err("SSH remote requires an explicitly trusted SSH credential".into());
            }
        }
        Ok(Self {
            endpoint,
            credential,
            requested: Cell::new(false),
            host_rejected: Cell::new(false),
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
            if let Some(ssh) = &credential.ssh {
                if !super::ssh::is_ssh(self.endpoint) {
                    return Err(Error::from_str(
                        "SSH credentials cannot be sent to this transport",
                    ));
                }
                if allowed.contains(CredentialType::USERNAME) {
                    return Cred::username(&credential.username);
                }
                if !allowed.contains(CredentialType::SSH_KEY) {
                    return Err(Error::from_str("SSH key authentication is required"));
                }
                return match &ssh.private_key {
                    Some(path) => {
                        Cred::ssh_key(&credential.username, None, path, Some(&ssh.passphrase))
                    }
                    None => Cred::ssh_key_from_agent(&credential.username),
                };
            }
            if !allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
                return Err(Error::from_str("Git authentication type is not supported"));
            }
            Cred::userpass_plaintext(&credential.username, &credential.password)
        });
        callbacks.certificate_check(|cert, _| {
            let Some(ssh) = self.credential.and_then(|c| c.ssh.as_ref()) else {
                return Ok(git2::CertificateCheckStatus::CertificatePassthrough);
            };
            use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
            let matches = cert
                .as_hostkey()
                .and_then(|key| key.hash_sha256())
                .is_some_and(|value| {
                    format!("SHA256:{}", STANDARD_NO_PAD.encode(value)) == ssh.fingerprint
                });
            if matches {
                Ok(git2::CertificateCheckStatus::CertificateOk)
            } else {
                self.host_rejected.set(true);
                Err(Error::from_str("SSH host key rejected"))
            }
        });
        callbacks
    }

    pub(super) fn error(&self, operation: &str, error: Error) -> NetworkError {
        if self.host_rejected.get() {
            return NetworkError::Failed(
                "SSH host key changed or is not trusted; verify the host fingerprint".into(),
            );
        }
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
        return Ok(true);
    }
    let url = Url::parse(value).map_err(|_| "invalid Git remote URL")?;
    if url.password().is_some() || (url.scheme() != "ssh" && !url.username().is_empty()) {
        return Err("embedded credentials in Git URLs are not allowed".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Git URL queries and fragments are not supported".into());
    }
    match url.scheme() {
        "https" | "file" | "ssh" => Ok(true),
        "git" => Ok(false),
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
