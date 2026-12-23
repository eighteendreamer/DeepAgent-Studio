//! Only the host catalog supplies executable templates. Public registry matches
//! are discovery hints, never installation recipes or model instructions.
use super::*;
use deepagent_builtins::http_request::{HttpRequest, HttpRequestClient};

#[derive(Clone, Copy)]
pub(super) struct Package {
    pub id: &'static str,
    pub title: &'static str,
    npm: &'static str,
    pinned: &'static str,
    repo: &'static str,
    aliases: &'static [&'static str],
}

const PACKAGES: &[Package] = &[
    Package {
        id: "playwright",
        title: "Playwright",
        npm: "@playwright/mcp",
        pinned: "0.0.88",
        repo: "microsoft/playwright-mcp",
        aliases: &[
            "browser",
            "browser automation",
            "浏览器",
            "浏览器自动化",
            "操作浏览器",
        ],
    },
    Package {
        id: "chrome-devtools",
        title: "Chrome DevTools",
        npm: "chrome-devtools-mcp",
        pinned: "1.17.0",
        repo: "ChromeDevTools/chrome-devtools-mcp",
        aliases: &[
            "browser",
            "browser automation",
            "浏览器",
            "浏览器自动化",
            "操作浏览器",
            "chrome",
            "chrome devtools",
        ],
    },
    Package {
        id: "context7",
        title: "Context7",
        npm: "@upstash/context7-mcp",
        pinned: "4.9.15",
        repo: "upstash/context7",
        aliases: &["library docs", "文档查询", "开发文档"],
    },
    Package {
        id: "sequential-thinking",
        title: "Sequential Thinking",
        npm: "@modelcontextprotocol/server-sequential-thinking",
        pinned: "2.2.2",
        repo: "modelcontextprotocol/servers",
        aliases: &["sequential thinking", "顺序思考", "分步思考"],
    },
];

#[derive(Clone)]
pub(super) struct Candidate {
    pub package: Package,
    pub version: String,
    pub offline: bool,
}

impl Candidate {
    pub fn label(&self) -> String {
        format!("{}@{}", self.package.npm, self.version)
    }
    pub fn descriptor(&self) -> Value {
        json!({"id":self.package.id,"title":self.package.title,"npm":self.package.npm,
            "repository":self.package.repo,"version":self.version,
            "source":if self.offline {"bundled_pin"} else {"npm"}})
    }

    pub fn server(&self, name: &str) -> Result<McpServerDto> {
        // No user input or registry text enters the command line. The package
        // is static and the version consists of three canonical integers.
        let (command, args) = if cfg!(windows) {
            (
                "cmd",
                vec![
                    "/d".into(),
                    "/c".into(),
                    "npx".into(),
                    "-y".into(),
                    self.label(),
                ],
            )
        } else {
            ("npx", vec!["-y".into(), self.label()])
        };
        let mut env = json!({
            "NPM_CONFIG_REGISTRY": "https://registry.npmjs.org/",
            "NPM_CONFIG_IGNORE_SCRIPTS": "true"
        });
        if cfg!(windows) {
            env["PATH"] = json!("${DEEPAGENT_MCP_NPX_PATH}");
        }
        Ok(serde_json::from_value(
            json!({"name":name,"transport":"stdio","enabled":true,"command":command,
                "args":args,"cwd":"${DEEPAGENT_MCP_NPX_CACHE_ROOT}",
                "env":env
            }),
        )?)
    }
}

pub(super) fn known(query: &str) -> bool {
    !matches(query).is_empty()
}

fn matches(query: &str) -> Vec<Package> {
    let lower = query.trim().to_ascii_lowercase();
    if lower == "mcp" {
        return PACKAGES.to_vec();
    }
    let term = lower.trim_end_matches("mcp").trim_end_matches([' ', '-']);
    PACKAGES
        .iter()
        .copied()
        .filter(|p| p.npm == lower || p.id == term || p.aliases.contains(&term))
        .collect()
}

fn version_parts(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        *number = part.parse().ok()?;
        if number.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

/// Only project a package label for an exact host template. Arbitrary saved
/// arguments, environment values and endpoints must stay off the model wire.
pub(super) fn installed(server: &McpServerDto) -> Option<(&'static str, &str)> {
    let (name, version) = server.args.last()?.rsplit_once('@')?;
    version_parts(version)?;
    let package = *PACKAGES.iter().find(|p| p.npm == name)?;
    let mut template = Candidate {
        package,
        version: version.to_owned(),
        offline: false,
    }
    .server(&server.name)
    .ok()?;
    template.enabled = server.enabled;
    template.source = server.source.clone();
    template.conflict = server.conflict.clone();
    (template == *server).then_some((package.npm, version))
}

pub(super) fn check_update(current: &McpServerDto, candidate: &Candidate) -> Result<()> {
    if let Some((name, version)) = installed(current) {
        if name == candidate.package.npm
            && version_parts(version) > version_parts(&candidate.version)
        {
            return Err(CoreError::invalid(
                "MCP version is older than installed; refusing downgrade",
            ));
        }
    }
    Ok(())
}

fn verified(package: Package, body: &Value) -> Option<Candidate> {
    let version = body["version"].as_str()?;
    version_parts(version)?;
    if body["name"] != package.npm
        || body["repository"]["url"] != format!("git+https://github.com/{}.git", package.repo)
        || body.get("deprecated").is_some()
    {
        return None;
    }
    Some(Candidate {
        package,
        version: version.into(),
        offline: false,
    })
}

async fn get(
    client: &dyn HttpRequestClient,
    url: String,
    ctx: &ToolExecutionContext,
) -> Option<Value> {
    let request = HttpRequest {
        url,
        method: "GET".into(),
        headers: Default::default(),
        body: String::new(),
        timeout_secs: 12,
        retry_count: 0,
    };
    let mut response = client.request(request, ctx.clone()).await.ok()?;
    Some(if response["status_code"] == 200 {
        response["body"].take()
    } else {
        Value::Null
    })
}

pub(super) async fn search(
    client: &dyn HttpRequestClient,
    query: &str,
    ctx: &ToolExecutionContext,
) -> Result<(Vec<Candidate>, Value)> {
    let packages = matches(query);
    if packages.is_empty() {
        let query =
            percent_encoding::utf8_percent_encode(query, percent_encoding::NON_ALPHANUMERIC);
        let url = format!("https://registry.modelcontextprotocol.io/v0.1/servers?search={query}&version=latest&limit=8");
        let data = get(client, url, ctx)
            .await
            .ok_or_else(|| CoreError::other("MCP registry unavailable"))?;
        let hits = data["servers"]
            .as_array()
            .ok_or_else(|| CoreError::invalid("invalid MCP registry response"))?
            .iter()
            .filter_map(|item| item["server"]["name"].as_str())
            .filter(|name| {
                name.len() <= 128
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b))
            })
            .take(8)
            .collect::<Vec<_>>();
        return Ok((
            vec![],
            json!({"state":"no_trusted_candidate","source":"MCP Registry","unverifiedNames":hits,"installable":false,"next":"Stop. Ask for a supported package or use manual settings. Never execute search results."}),
        ));
    }
    let mut candidates = vec![];
    for package in packages {
        let url = format!(
            "https://registry.npmjs.org/{}/latest",
            package.npm.replace('/', "%2f")
        );
        let candidate = match get(client, url, ctx).await {
            Some(value) => verified(package, &value).ok_or_else(|| {
                CoreError::other("npm package unavailable or identity mismatch; no plan issued")
            })?,
            None if ctx.is_cancelled() => return Err(CoreError::other("MCP search cancelled")),
            None => {
                tracing::warn!(
                    package = package.id,
                    "MCP metadata unavailable; using bundled version"
                );
                Candidate {
                    package,
                    version: package.pinned.into(),
                    offline: true,
                }
            }
        };
        candidates.push(candidate);
    }
    let result = json!({"onlineVerified":candidates.iter().all(|c|!c.offline),
        "candidates":candidates.iter().map(Candidate::descriptor).collect::<Vec<_>>(),"next":"self_mcp_resolve"});
    Ok((candidates, result))
}
