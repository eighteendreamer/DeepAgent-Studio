use super::{writes::WriteLock, GitRepository};
use git2::{Error, ErrorCode};

pub struct RemoteConfig {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}
pub struct ConnectionConfig {
    pub name: String,
    pub email: String,
    pub remotes: Vec<RemoteConfig>,
}

impl GitRepository {
    pub fn connection_config(&self) -> Result<ConnectionConfig, Error> {
        let config = self.repo.config()?;
        let read = |key: &str| match config.get_string(key) {
            Ok(v) => Ok(v),
            Err(e) if e.code() == ErrorCode::NotFound => Ok(String::new()),
            Err(e) => Err(e),
        };
        let mut remotes = Vec::new();
        for name in self.repo.remotes()?.iter() {
            let name = name?.ok_or_else(|| Error::from_str("non UTF-8 remote name"))?;
            let remote = self.repo.find_remote(name)?;
            remotes.push(RemoteConfig {
                name: name.into(),
                fetch_url: remote.url()?.into(),
                push_url: remote.pushurl()?.unwrap_or(remote.url()?).into(),
            });
        }
        Ok(ConnectionConfig {
            name: read("user.name")?,
            email: read("user.email")?,
            remotes,
        })
    }
    pub fn set_identity(&self, name: &str, email: &str) -> Result<(), Error> {
        if [name, email]
            .iter()
            .any(|s| s.is_empty() || s.len() > 256 || s.contains(['\n', '\r', '\0']))
        {
            return Err(Error::from_str("invalid repository identity"));
        }
        let _lock = WriteLock::acquire(&self.repo)?;
        let mut config = self.repo.config()?;
        config.set_str("user.name", name)?;
        config.set_str("user.email", email)
    }
}
