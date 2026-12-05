//! Native Git transport with a killable process boundary. Hosts dispatch the worker
//! before starting their UI/runtime. No Git, shell or credential helper is run.
//! This is an internal, versioned stdin/stdout protocol, not a harness endpoint.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Read, path::PathBuf};

mod checkout_attributes;
mod fetch;
mod process;
mod pull;
pub(crate) use checkout_attributes::checkout_attributes;
pub(crate) use pull::clean as clean_checkout;
mod push;
mod ssh;
mod transport;
pub use fetch::{fetch_plan, FetchPlan, FetchTarget};
pub use process::NetworkWorker;
pub use pull::{FastForwardPull, PullResult};
pub use push::{push_plan, PushPlan, PushRequest, PushResult};
pub use ssh::{SshAuthentication, SshHostInfo, SshHostRequest};
pub fn display_endpoint(value: &str) -> String {
    let unsafe_scp = !std::path::Path::new(value).is_absolute()
        && !value.contains("://")
        && value
            .split_once('@')
            .is_some_and(|(user, _)| user.contains(':'));
    if unsafe_scp || transport::endpoint(value).is_err() {
        "[远端地址包含不支持的配置或内嵌凭据，请先清理 Git 配置]".into()
    } else {
        value.into()
    }
}

const WORKER_FLAG: &str = "--deepagent-git-network-worker";
const VERSION: u32 = 2;
const MAX_REQUEST: usize = 64 * 1024;
const MAX_RESPONSE: usize = 16 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum NetworkError {
    AuthenticationRequired,
    Failed(String),
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthenticationRequired => f.write_str("Git HTTP authentication is required"),
            Self::Failed(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for NetworkError {}
impl From<String> for NetworkError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}
impl From<&str> for NetworkError {
    fn from(message: &str) -> Self {
        Self::Failed(message.into())
    }
}

// Intentionally no Debug: requests carry secrets and must never be logged.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteCredential {
    endpoint: String,
    username: String,
    password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ssh: Option<SshAuthentication>,
}

pub type HttpCredential = RemoteCredential;

impl RemoteCredential {
    /// Credentials are scoped to the complete configured endpoint, not a host.
    pub fn new(endpoint: String, username: String, password: String) -> Self {
        Self {
            endpoint,
            username,
            password,
            ssh: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchRequest {
    version: u32,
    pub project_path: PathBuf,
    pub all: bool,
    pub credentials: HashMap<String, HttpCredential>,
}

impl FetchRequest {
    pub fn new(project_path: PathBuf, all: bool) -> Self {
        Self {
            version: VERSION,
            project_path,
            all,
            credentials: HashMap::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FetchResult {
    pub fetched: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    version: u32,
    result: Option<NetworkResult>,
    error: Option<NetworkError>,
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    content = "request",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Request {
    Fetch(FetchRequest),
    Push(PushRequest),
    SshHost(SshHostRequest),
}

#[derive(Serialize)]
struct RequestEnvelope<'a, T> {
    operation: &'static str,
    request: &'a T,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "operation",
    content = "result",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum NetworkResult {
    Fetch(FetchResult),
    Push(PushResult),
    SshHost(SshHostInfo),
}

/// Call at the start of a host's synchronous main, before initializing logging
/// or a runtime. Returns false for every ordinary application invocation.
pub fn worker_entry() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(WORKER_FLAG)) {
        return false;
    }
    let outcome = if args.next().is_some() {
        Err("invalid Git network worker invocation".into())
    } else {
        serve(std::io::stdin().lock())
    };
    let (result, error) = match outcome {
        Ok(result) => (Some(result), None),
        Err(error) => (None, Some(error)),
    };
    // Errors deliberately exclude raw JSON, remote URLs and server messages.
    let _ = serde_json::to_writer(
        std::io::stdout().lock(),
        &Response {
            version: VERSION,
            result,
            error,
        },
    );
    true
}

fn serve(input: impl Read) -> Result<NetworkResult, NetworkError> {
    let mut bytes = Vec::new();
    input
        .take((MAX_REQUEST + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot read Git network request")?;
    if bytes.len() > MAX_REQUEST {
        return Err("Git network request exceeds size limit".into());
    }
    let request: Request =
        serde_json::from_slice(&bytes).map_err(|_| "invalid Git network request")?;
    let version = match &request {
        Request::Fetch(r) => r.version,
        Request::Push(r) => r.version,
        Request::SshHost(r) => r.version,
    };
    if version != VERSION {
        return Err("unsupported Git network request version".into());
    }
    match request {
        Request::Fetch(request) => fetch::execute(&request).map(NetworkResult::Fetch),
        Request::Push(request) => push::execute(&request).map(NetworkResult::Push),
        Request::SshHost(request) => ssh::inspect(&request).map(NetworkResult::SshHost),
    }
}
