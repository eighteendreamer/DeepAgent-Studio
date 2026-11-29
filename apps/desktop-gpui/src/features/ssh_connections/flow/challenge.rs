use super::*;

#[derive(Clone)]
pub(super) enum Step {
    Host(SshHostKeyChallenge),
    Authentication(SshAuthenticationChallenge),
}
impl Step {
    pub fn from_outcome(outcome: SshConnectionAttempt) -> Option<Self> {
        match outcome {
            SshConnectionAttempt::Connected => None,
            SshConnectionAttempt::ConfirmationRequired { challenge } => {
                Some(Self::Host(*challenge))
            }
            SshConnectionAttempt::AuthenticationRequired { challenge } => {
                Some(Self::Authentication(*challenge))
            }
        }
    }
    pub fn ids(&self) -> (String, String) {
        match self {
            Self::Host(c) => (c.attempt_id.clone(), c.challenge_id.clone()),
            Self::Authentication(c) => (c.attempt_id.clone(), c.challenge_id.clone()),
        }
    }
    pub fn connection(&self) -> &str {
        match self {
            Self::Host(c) => &c.connection_id,
            Self::Authentication(c) => &c.connection_id,
        }
    }
    pub fn expires(&self) -> i64 {
        match self {
            Self::Host(c) => c.expires_at_ms,
            Self::Authentication(c) => c.expires_at_ms,
        }
    }
    pub fn title(&self) -> &'static str {
        match self {
            Self::Host(_) => "首次连接：核验主机身份",
            Self::Authentication(_) => "SSH 身份认证",
        }
    }
    pub fn validate(&self, connection: &str, attempt: Option<&str>) -> Result<(), String> {
        let (id, challenge) = self.ids();
        if self.connection() != connection
            || id.is_empty()
            || challenge.is_empty()
            || attempt.is_some_and(|expected| expected != id)
        {
            return Err("SSH 挑战身份不匹配，请重新连接".into());
        }
        if let Self::Host(c) = self {
            let proxy = c.proxy.as_ref();
            let proxy_valid = proxy.is_none_or(|p| {
                matches!(p.mode, SshProxyType::HttpConnect | SshProxyType::Socks5)
                    && !p.host.is_empty()
                    && p.port > 0
            });
            let route_valid = match c.route {
                "direct" => c.proxy.is_none() && c.jump.is_none(),
                "jump" => {
                    proxy_valid
                        && c.jump.as_ref().is_some_and(|j| {
                            !j.host.is_empty() && !j.username.is_empty() && j.port > 0
                        })
                }
                "http_connect" | "socks5" => {
                    c.jump.is_none()
                        && proxy.is_some_and(|p| {
                            matches!(
                                (p.mode, c.route),
                                (SshProxyType::HttpConnect, "http_connect")
                                    | (SshProxyType::Socks5, "socks5")
                            ) && p.port > 0
                                && !p.host.is_empty()
                        })
                }
                _ => false,
            };
            let role_valid = match c.role {
                "target" => true,
                "jump" => {
                    c.route == "jump"
                        && c.jump.as_ref().is_some_and(|j| {
                            j.host == c.host && j.port == c.port && j.username == c.username
                        })
                }
                _ => false,
            };
            if c.kind != "unknown_host" || !route_valid || !role_valid {
                return Err("SSH 主机核验范围不匹配，请重新连接".into());
            }
        }
        if self.expires() <= now() {
            return Err("确认已过期，请重新连接".into());
        }
        Ok(())
    }
}
