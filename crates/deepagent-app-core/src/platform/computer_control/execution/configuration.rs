//! The same private MCP owner lifecycle, with separate immutable capability manifests.
use super::*;

pub(super) fn prepare(
    state_root: &Path,
    grant: &ResourceGrant,
    binary: &Path,
    session: &str,
    run: &str,
) -> Result<(tempfile::TempDir, McpServerConfig)> {
    std::fs::create_dir_all(state_root)
        .map_err(|e| CoreError::other(format!("computer state directory: {e}")))?;
    let files = tempfile::Builder::new()
        .prefix("control-")
        .tempdir_in(state_root)
        .map_err(|e| CoreError::other(format!("computer instance directory: {e}")))?;
    let identity = grant.identity();
    // Keep the existing driver session bound even for permanent desktop grants.
    let session_limit = 8 * 60 * 60;
    let ttl = identity
        .expires_at
        .map(|expires_at| (expires_at.saturating_sub(now_ms()) / 1000).clamp(1, session_limit))
        .unwrap_or(session_limit);
    let idle_timeout = ttl.min(5 * 60);
    let mut tools = OBSERVE.to_vec();
    let mut resources = json!({
        "apps": [{"executable":identity.executable,"windows":"all","launch":false}],
        "desktop":{"display":false}
    });
    let policy = if let Some(browser) = grant.browser() {
        tools = vec![
            "start_session",
            "end_session",
            "browser_prepare",
            "get_browser_state",
            "browser_navigate",
        ];
        if identity.control {
            tools.extend(["browser_click", "browser_type"]);
        }
        let mut origins = browser.origins.clone();
        origins.push("about:blank".into());
        resources["browser"] = json!({"profiles":[{"kind":"isolated"}], "origins":origins});
        json!({"allow":{"rules":tools.iter().map(|name| background_rule(name)).collect::<Vec<_>>()}})
    } else {
        // These operations have no delivery_mode in the Driver contract.
        // Never add them to a background-only manifest, even as optional rules.
        if identity.control && identity.foreground {
            tools.extend(["bring_to_front", "set_agent_cursor_motion"]);
        }
        let direct = tools.clone();
        if identity.control {
            tools.extend_from_slice(INPUT);
        }
        json!({"allow":{"tools":direct,"rules": if identity.control {
            INPUT.iter().map(|name| {
                if identity.foreground {
                    json!({"tool":name,"constraints":{"delivery_mode":{"allowed":["background","foreground"]}}})
                } else {
                    background_rule(name)
                }
            }).collect::<Vec<_>>()
        } else { Vec::new() }}})
    };
    let manifest = json!({"version":3,"expires_after":format!("{ttl}s"),"idle_timeout":format!("{idle_timeout}s"),
        "allow":{"tools":tools},"resources":resources});
    let manifest_path = files.path().join("manifest.json");
    let policy_path = files.path().join("policy.yaml");
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest)?)
        .map_err(|e| CoreError::other(format!("computer manifest: {e}")))?;
    // JSON is a YAML subset; use the existing upstream policy parser.
    std::fs::write(&policy_path, serde_json::to_vec(&policy)?)
        .map_err(|e| CoreError::other(format!("computer policy: {e}")))?;
    let config = serde_json::from_value(json!({
        "command":binary,"args":["mcp","--cursor-reduced-motion","auto"],"cwd":files.path(),"response_limit_bytes":16*1024*1024,
        "env":{
            "CUA_DRIVER_RS_HOME":files.path().join("state"),
            "CUA_DRIVER_BROWSER_PROFILE_ROOT":files.path().join("profiles"),
            "CUA_DRIVER_PERMISSION_MODE":"bounded",
            "CUA_DRIVER_CAPABILITY_MANIFEST_FILE":manifest_path,"CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED":"1",
            "CUA_DRIVER_POLICY_FILE":policy_path,"CUA_DRIVER_RS_UPDATE_CHECK":"0",
            "CUA_DRIVER_RS_TELEMETRY_ENABLED":"0","DO_NOT_TRACK":"1",
            "DEEPAGENT_CHAT_SESSION":session,"DEEPAGENT_RUN_ID":run
        }
    }))?;
    Ok((files, config))
}

fn background_rule(name: &str) -> serde_json::Value {
    json!({"tool":name,"constraints":{"delivery_mode":{"optional":true,"allowed":["background"]}}})
}
