use super::{
    transport::{endpoint, local_error},
    NetworkError, RemoteCredential, VERSION,
};
use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, path::PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SshAuthentication {
    pub private_key: Option<PathBuf>,
    pub passphrase: String,
    pub fingerprint: String,
}

impl RemoteCredential {
    pub fn username(&self) -> &str {
        &self.username
    }
    pub fn private_key(&self) -> Option<&std::path::Path> {
        self.ssh.as_ref().and_then(|ssh| ssh.private_key.as_deref())
    }
    pub fn fingerprint(&self) -> Option<&str> {
        self.ssh.as_ref().map(|ssh| ssh.fingerprint.as_str())
    }
    pub fn reconfigure(
        previous: Option<&Self>,
        endpoint: String,
        kind: &str,
        username: String,
        key: Option<PathBuf>,
        fingerprint: Option<String>,
        secret: Option<String>,
    ) -> Result<Self, NetworkError> {
        let previous = previous.filter(|c| c.endpoint == endpoint && c.username == username);
        if username.is_empty() || username.len() > 256 || username.contains(['\0', '\r', '\n']) {
            return Err("invalid Git authentication username".into());
        }
        if kind == "https" {
            if !endpoint.starts_with("https://") && !endpoint.starts_with("http://") {
                return Err("HTTP credential requires HTTP(S) remote".into());
            }
            let password = secret
                .or_else(|| {
                    previous
                        .filter(|c| c.ssh.is_none())
                        .map(|c| c.password.clone())
                })
                .filter(|s| !s.is_empty() && s.len() <= 16384)
                .ok_or("Git password/token is required")?;
            return Ok(Self::new(endpoint, username, password));
        }
        if !matches!(kind, "ssh_key" | "ssh_agent") {
            return Err("unknown Git authentication method".into());
        }
        if kind == "ssh_key" && key.is_none() {
            return Err("SSH private key path is required".into());
        }
        let key = if kind == "ssh_key" { key } else { None };
        let passphrase = secret
            .or_else(|| {
                previous
                    .and_then(|c| c.ssh.as_ref())
                    .filter(|ssh| ssh.private_key == key)
                    .map(|ssh| ssh.passphrase.clone())
            })
            .unwrap_or_default();
        if passphrase.len() > 16384 {
            return Err("SSH passphrase exceeds size limit".into());
        }
        Self::ssh(
            endpoint,
            username,
            key,
            passphrase,
            fingerprint.ok_or("SSH host fingerprint must be explicitly confirmed")?,
        )
    }
    pub fn ssh(
        endpoint: String,
        username: String,
        private_key: Option<PathBuf>,
        passphrase: String,
        fingerprint: String,
    ) -> Result<Self, NetworkError> {
        super::ssh::validate(&endpoint, &username, private_key.as_deref(), &fingerprint)?;
        Ok(Self {
            endpoint,
            username,
            password: String::new(),
            ssh: Some(SshAuthentication {
                private_key,
                passphrase,
                fingerprint,
            }),
        })
    }
    pub fn kind(&self) -> &'static str {
        match &self.ssh {
            Some(ssh) if ssh.private_key.is_some() => "ssh_key",
            Some(_) => "ssh_agent",
            None => "https",
        }
    }
}

pub(super) fn validate(
    url: &str,
    username: &str,
    key: Option<&std::path::Path>,
    fingerprint: &str,
) -> Result<(), NetworkError> {
    if !is_ssh(url) || username.is_empty() || username.contains(['\0', '\n', '\r']) {
        return Err("invalid SSH endpoint or username".into());
    }
    endpoint(url)?;
    let bytes = fingerprint
        .strip_prefix("SHA256:")
        .and_then(|v| STANDARD_NO_PAD.decode(v).ok());
    if !bytes.is_some_and(|value| value.len() == 32) {
        return Err("SSH host fingerprint must be a SHA256 fingerprint".into());
    }
    if let Some(key) = key {
        if !key.is_absolute() || !key.is_file() {
            return Err("SSH private key must be an existing absolute file path".into());
        }
    }
    Ok(())
}

pub(super) fn is_ssh(url: &str) -> bool {
    url.starts_with("ssh://")
        || (!url.contains("://") && !std::path::Path::new(url).is_absolute() && url.contains(':'))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SshHostRequest {
    pub(super) version: u32,
    pub project_path: PathBuf,
    endpoint: String,
}
impl SshHostRequest {
    pub fn new(project_path: PathBuf, endpoint: String) -> Result<Self, NetworkError> {
        if !is_ssh(&endpoint) {
            return Err("host inspection requires an SSH remote".into());
        }
        super::transport::endpoint(&endpoint)?;
        Ok(Self {
            version: VERSION,
            project_path,
            endpoint,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SshHostInfo {
    pub fingerprint: String,
}

pub(super) fn inspect(request: &SshHostRequest) -> Result<SshHostInfo, NetworkError> {
    if !is_ssh(&request.endpoint) {
        return Err("host inspection requires an SSH remote".into());
    }
    endpoint(&request.endpoint)?;
    let repo = git2::Repository::discover(&request.project_path).map_err(local_error)?;
    let observed = RefCell::new(None);
    let mut callbacks = git2::RemoteCallbacks::new();
    callbacks.certificate_check(|cert, _| {
        let key = cert
            .as_hostkey()
            .and_then(|key| key.hash_sha256())
            .ok_or_else(|| git2::Error::from_str("SSH host fingerprint unavailable"))?;
        *observed.borrow_mut() = Some(SshHostInfo {
            fingerprint: format!("SHA256:{}", STANDARD_NO_PAD.encode(key)),
        });
        // Observation never authenticates or executes a command. Trust is an
        // explicit later credential-save operation in the host UI.
        Err(git2::Error::from_str("SSH host observation completed"))
    });
    let mut remote = repo
        .remote_anonymous(&request.endpoint)
        .map_err(local_error)?;
    let _ = remote.connect_auth(git2::Direction::Fetch, Some(callbacks), None);
    drop(remote);
    observed.into_inner().ok_or_else(|| {
        "unable to inspect SSH host; connection or host-key negotiation failed".into()
    })
}
