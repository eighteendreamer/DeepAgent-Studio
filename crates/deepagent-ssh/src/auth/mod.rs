//! 认证与身份：SSH agent 私钥代理、多因素认证质询、身份候选与解析。

pub(crate) mod agent;
pub(crate) mod authentication_challenge;
pub(crate) mod authentication_factors;
pub(crate) mod default_identities;
pub(crate) mod private_identity;
pub(crate) mod public_key_candidates;
pub(crate) mod transport_authentication;
