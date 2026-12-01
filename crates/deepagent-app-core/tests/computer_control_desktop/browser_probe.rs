//! P3 feasibility gate against the published, pinned Driver. No production browser grant yet.
use super::*;
use deepagent_mcp::{McpClient, McpServerConfig, StdioTransport};
use sha2::{Digest, Sha256};
mod fixture;
mod host;
#[cfg(all(feature = "keychain", feature = "web"))]
mod live;
mod navigation;
mod tabs;

const SESSION: &str = "deepagent-p3-owned-probe";
const TOOLS: &[&str] = &[
    "start_session",
    "end_session",
    "browser_prepare",
    "get_browser_state",
    "browser_navigate",
    "browser_click",
    "browser_type",
];

#[tokio::test]
#[ignore = "P3 opt-in: launches a disposable isolated system browser; loopback fixtures only"]
async fn isolated_browser_scope_and_cleanup() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let binary = PathBuf::from(std::env::var_os("DEEPAGENT_CUA_CANDIDATE_BINARY").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap())),
        "8586cb87744fa0f59a8491c55781b25df81d615d29f1762d10b2ae0eb01b9896"
    );
    let blocked = Arc::new(fixture::Server::start(None));
    let allowed = Arc::new(fixture::Server::start(Some(blocked.url("/page"))));
    let files = tempfile::tempdir().unwrap();
    let client = Arc::new(McpClient::new(Arc::new(
        StdioTransport::spawn(&config(&binary, files.path(), &allowed.origin)).unwrap(),
    )));
    client.initialize("deepagent-p3-feasibility").await.unwrap();
    let tools = client.list_tools().await.unwrap();
    let mut names = tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>();
    let mut expected = TOOLS.to_vec();
    names.sort_unstable();
    expected.sort_unstable();
    assert_eq!(names, expected, "only typed browser/lifecycle tools");
    let checker = {
        let client = client.clone();
        let allowed = allowed.clone();
        let blocked = blocked.clone();
        tokio::spawn(async move { check(&client, &allowed, &blocked).await })
    };
    // A failed assertion still ends the session and closes the process-owning MCP transport.
    let checked = checker.await;
    let ended = request(&client, "end_session", json!({"session": SESSION})).await;
    let profiles = files.path().join("profiles");
    let session_cleanup = if let Ok(process) = &checked {
        tokio::time::timeout(Duration::from_secs(10), async {
            while !process.exited() || !profiles_empty(&profiles) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
    } else {
        Ok(())
    };
    // Close even if session-end cleanup failed; do not leave a failed test browser behind.
    client.close().await.unwrap();
    assert!(!ended["isError"].as_bool().unwrap_or(false), "{ended}");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !profiles_empty(&profiles) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("isolated_new profile must be removed after session/transport end");
    let process = checked.expect("P3 scope checks must pass");
    session_cleanup.expect("end_session must clean browser/profile before MCP transport closes");
    assert!(
        process.exited(),
        "owned browser process must exit, not merely hide its windows"
    );
    files.close().unwrap();
    println!(
        "P3 isolated profile, text input oracle, exact origins, stale refs and cleanup passed"
    );
}

fn profiles_empty(path: &Path) -> bool {
    !path.exists() || std::fs::read_dir(path).unwrap().next().is_none()
}

fn config(binary: &Path, root: &Path, origin: &str) -> McpServerConfig {
    // Bootstrap bind attests a native window before it can mint a browser target.
    // This is only a feasibility fixture: production must additionally bind its
    // host-side owner record to the PID/window returned by isolated preparation.
    let edge = PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap())
        .join("Microsoft/Edge/Application/msedge.exe");
    assert!(edge.is_file(), "this opt-in probe requires system Edge");
    let manifest = root.join("manifest.json");
    let policy = root.join("policy.yaml");
    std::fs::write(
        &manifest,
        serde_json::to_vec(&json!({
            "version": 3, "expires_after": "5m", "idle_timeout": "2m",
            "allow": {"tools": TOOLS},
            "resources": {
                "apps": [{"executable": edge, "windows": "all", "launch": false}],
                "browser": {"profiles": [{"kind": "isolated"}], "origins": ["about:blank", origin]},
                "desktop": {"display": false}
            }
        }))
        .unwrap(),
    )
    .unwrap();
    std::fs::write(
        &policy,
        serde_json::to_vec(&json!({"allow": {"rules": TOOLS.iter().map(|name| json!({
            "tool": name,
            "constraints": {"delivery_mode": {"optional": true, "allowed": ["background"]}}
        })).collect::<Vec<_>>()}}))
        .unwrap(),
    )
    .unwrap();
    serde_json::from_value(json!({
        "command": binary, "args": ["mcp"], "cwd": root,
        "response_limit_bytes": 4 * 1024 * 1024,
        "env": {
            "CUA_DRIVER_RS_HOME": root.join("state"),
            "CUA_DRIVER_BROWSER_PROFILE_ROOT": root.join("profiles"),
            "CUA_DRIVER_PERMISSION_MODE": "bounded",
            "CUA_DRIVER_CAPABILITY_MANIFEST_FILE": manifest,
            "CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED": "1",
            "CUA_DRIVER_POLICY_FILE": policy,
            "CUA_DRIVER_RS_TELEMETRY_ENABLED": "0",
            "CUA_DRIVER_RS_UPDATE_CHECK": "0", "DO_NOT_TRACK": "1"
        }
    }))
    .unwrap()
}

async fn request(client: &McpClient, name: &str, args: Value) -> Value {
    match tokio::time::timeout(Duration::from_secs(30), client.call_tool(name, args)).await {
        Ok(Ok(reply)) => serde_json::to_value(reply).unwrap(),
        Ok(Err(error)) => json!({"isError": true, "transport_error": error.to_string()}),
        Err(_) => panic!("P3 tool deadline: {name}"),
    }
}

async fn ok(client: &McpClient, name: &str, args: Value) -> Value {
    let reply = request(client, name, args).await;
    assert!(
        !reply["isError"].as_bool().unwrap_or(false),
        "{name}: {reply}"
    );
    let state = &reply["structuredContent"];
    assert!(
        state["status"] == "ok"
            || matches!(state["effect"].as_str(), Some("confirmed" | "unverifiable")),
        "{name}: {reply}"
    );
    reply["structuredContent"].clone()
}

async fn denied(client: &McpClient, name: &str, args: Value, reason: &str) {
    let reply = request(client, name, args).await;
    assert!(
        reply["isError"] == true || reply["structuredContent"]["effect"] == "refused",
        "{name} must refuse: {reply}"
    );
    assert!(reply.to_string().contains(reason), "{name}: {reply}");
}

fn address(target: &str, tab: &str) -> Value {
    json!({"session": SESSION, "target_id": target, "tab_id": tab})
}

fn named_ref(state: &Value, label: &str) -> String {
    state["refs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == label)
        .unwrap_or_else(|| panic!("missing synthetic ref {label}: {state}"))["ref"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn check(
    client: &McpClient,
    allowed: &fixture::Server,
    blocked: &fixture::Server,
) -> fixture::OwnedProcess {
    let started = request(client, "start_session", json!({"session": SESSION})).await;
    assert!(!started["isError"].as_bool().unwrap_or(false), "{started}");
    denied(client, "click", json!({}), "tool").await;
    let prepared = ok(
        client,
        "browser_prepare",
        json!({
            "session": SESSION, "allow_launch": true, "profile": {"mode": "isolated_new"}
        }),
    )
    .await;
    assert_eq!(prepared["action"], "launched_isolated_browser");
    assert_eq!(prepared["lifecycle"]["process_ends_with_session"], true);
    assert_eq!(
        prepared["lifecycle"]["profile_persists_after_session"],
        false
    );
    let pid = prepared["prepared_pid"].as_u64().unwrap() as u32;
    let process = fixture::OwnedProcess::witness(pid);
    let mut last_binding = Value::Null;
    let bound = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            for window in fixture::windows(pid) {
                let reply = request(
                    client,
                    "get_browser_state",
                    json!({
                        "session": SESSION, "pid": pid, "window_id": window
                    }),
                )
                .await;
                if reply["structuredContent"]["binding_quality"] == "exact" {
                    return (window, reply["structuredContent"].clone());
                }
                if reply["isError"] == true {
                    panic!("owned browser binding refused: {reply}");
                }
                last_binding = reply;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("owned PID exact binding failed: {last_binding}"));
    denied(
        client,
        "browser_prepare",
        json!({
            "session": SESSION, "pid": pid, "window_id": bound.0,
            "strategy": {"kind": "existing_profile"}
        }),
        "outside the capability manifest",
    )
    .await;
    let target = bound.1["target_id"].as_str().unwrap();
    let tabs = bound.1["tabs"].as_array().unwrap();
    assert_eq!(
        tabs.len(),
        1,
        "fresh isolated browser must have exactly one initial tab"
    );
    let tab = tabs[0]["tab_id"].as_str().unwrap();
    let mut scope = address(target, tab);
    scope["url"] = json!(blocked.url("/page"));
    denied(
        client,
        "browser_navigate",
        scope.clone(),
        "outside the capability manifest",
    )
    .await;
    assert_eq!(
        blocked.page_reads(),
        0,
        "denied origin must not be requested"
    );
    for url in [
        allowed.url("/page").replacen("http:", "https:", 1),
        allowed.url("/page").replacen("127.0.0.1", "localhost", 1),
    ] {
        scope["url"] = json!(url);
        denied(
            client,
            "browser_navigate",
            scope.clone(),
            "outside the capability manifest",
        )
        .await;
    }
    scope["url"] = json!(allowed.url("/page"));
    ok(client, "browser_navigate", scope).await;
    allowed.until(|value| value["ready"] == true).await;
    let mut observation = address(target, tab);
    observation["snapshot_format"] = json!("semantic_v2");
    let first = ok(client, "get_browser_state", observation.clone()).await;
    let old = named_ref(&first, "P3 increment");
    let second = ok(client, "get_browser_state", observation.clone()).await;
    let mut click = address(target, tab);
    click["ref"] = json!(old);
    click["input_route"] = json!("dom_event");
    denied(client, "browser_click", click.clone(), "browser_ref_stale").await;
    assert_eq!(allowed.state()["clicks"], 0);
    click["ref"] = json!(named_ref(&second, "P3 increment"));
    ok(client, "browser_click", click.clone()).await;
    allowed.until(|value| value["clicks"] == 1).await;
    let current = ok(client, "get_browser_state", observation.clone()).await;
    let mut typing = address(target, tab);
    typing["ref"] = json!(named_ref(&current, "P3 input"));
    typing["text"] = json!("P3 合成内容🙂");
    typing["replace"] = json!(true);
    ok(client, "browser_type", typing).await;
    allowed
        .until(|value| value["text"] == "P3 合成内容🙂")
        .await;
    let mut wrong = observation.clone();
    wrong["target_id"] = json!("p3-not-a-target");
    denied(client, "get_browser_state", wrong, "refus").await;
    let mut wrong_tab = observation.clone();
    wrong_tab["tab_id"] = json!("p3-not-a-tab");
    denied(client, "get_browser_state", wrong_tab, "refus").await;
    let mut wrong_session = observation.clone();
    wrong_session["session"] = json!("p3-not-the-owner");
    denied(client, "get_browser_state", wrong_session, "refus").await;
    let mut navigation = address(target, tab);
    navigation["url"] = json!(allowed.url("/redirect"));
    let redirected = request(client, "browser_navigate", navigation).await;
    assert!(redirected["isError"] == true || redirected["structuredContent"]["status"] == "ok");
    blocked.until(|value| value["ready"] == true).await;
    denied(client, "get_browser_state", observation, "origin").await;
    // The redirect may be fetched by the browser; an origin grant is a control boundary,
    // not a browser network firewall. Out-of-scope page contents must not reach the model.
    assert_eq!(blocked.state()["clicks"], 0);
    process
}
