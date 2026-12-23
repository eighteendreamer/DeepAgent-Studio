#![allow(dead_code)]
//! Typed browser route. All native/CDP addresses come from this run's owned launch.
use super::*;
use std::collections::HashMap;
mod arguments;
mod tabs;
pub(super) use arguments::BrowserCall;

pub(super) struct OwnedBrowser {
    process: native::BrowserProcess,
    pid: u32,
    window: u64,
    target: String,
    tab: String,
    refs: HashMap<String, String>,
    tab_refs: HashMap<String, tabs::TabAddress>,
}

impl OwnedBrowser {
    fn address(&self, session: &str) -> serde_json::Value {
        json!({"session": session, "target_id": self.target, "tab_id": self.tab})
    }

    fn project_observation(&mut self, state: serde_json::Value) -> Result<ToolOutput> {
        let scope = deepagent_core::id::EventId::new().to_string();
        let mut index = 0;
        let mut excluded_frames = false;
        let mut projection = json!({
            "status": "ok", "page": state["page"], "scope": "main_frame",
            "snapshot_format": "semantic_v2", "refs": [], "content_refs": []
        });
        let mut outline = Vec::new();
        for field in ["refs", "content_refs"] {
            let rows = state[field].as_array().ok_or_else(|| {
                CoreError::invalid("browser observation omitted typed frame evidence")
            })?;
            for row in rows {
                // The reviewed Driver attests frame kind, but does not expose a
                // per-frame origin grant. This adapter admits main-frame rows only.
                // Never return its combined outline or opaque child-frame content.
                if row["frame"] != "main" {
                    excluded_frames = true;
                    continue;
                }
                let remote = opaque(&row["ref"])?;
                let reference = format!("br-{scope}:{index}");
                index += 1;
                if field == "refs" {
                    self.refs.insert(reference.clone(), remote);
                }
                let row = json!({
                    "ref":reference,"role":row["role"],"name":row["name"],
                    "value":row["value"],"states":row["states"],"actions":row["actions"],
                    "frame":"main", "visibility":row["visibility"]
                });
                outline.push(serde_json::to_string(&row)?);
                projection[field]
                    .as_array_mut()
                    .expect("projection arrays initialized")
                    .push(row);
            }
        }
        projection["excluded_frames"] = excluded_frames.into();
        projection["outline"] = outline.join("\n").into();
        // No arbitrary raw response fields: they may contain joined iframe text.
        Ok(ToolOutput::success(
            json!({"text":projection["outline"],"structuredContent":projection}),
        ))
    }
}

/// Driver action receipts can refuse with MCP isError=false. Preserve the
/// receipt for recovery, but never publish it as a successful host action.
fn normalize(mut output: ToolOutput) -> ToolOutput {
    let state = &output.value["structuredContent"];
    if state["status"] == "refused"
        || state["effect"] == "refused"
        || state.get("error").is_some_and(|error| !error.is_null())
    {
        output.ok = false;
    }
    output
}

impl RunLease {
    async fn browser_remote(
        &self,
        registry: &Arc<McpRegistry>,
        name: &str,
        args: serde_json::Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        self.current()?;
        let remote = registry
            .all_tools()
            .into_iter()
            .find(|tool| tool.local_name == name)
            .ok_or_else(|| CoreError::invalid("required typed browser tool unavailable"))?;
        let properties = remote.input_schema["properties"]
            .as_object()
            .ok_or_else(|| CoreError::invalid("unsupported browser Driver schema"))?;
        if args
            .as_object()
            .is_none_or(|args| args.keys().any(|key| !properties.contains_key(key)))
        {
            return Err(CoreError::invalid(
                "browser Driver schema differs from reviewed adapter",
            ));
        }
        Ok(normalize(
            McpToolAdapter::new(remote, registry.clone())
                .invoke_with_context(args, context)
                .await?,
        ))
    }

    async fn prepare_browser(
        &self,
        registry: &Arc<McpRegistry>,
        context: ToolExecutionContext,
    ) -> Result<OwnedBrowser> {
        // This private runtime uses a run-unique session, never the model's fields.
        let session = &self.server_name;
        let started = self
            .browser_remote(
                registry,
                "start_session",
                json!({"session":session}),
                context.clone(),
            )
            .await?;
        if !started.ok {
            return Err(CoreError::invalid("isolated browser session refused"));
        }
        let prepared = self
            .browser_remote(
                registry,
                "browser_prepare",
                json!({
                    "session":session,"allow_launch":true,"profile":{"mode":"isolated_new"}
                }),
                context.clone(),
            )
            .await?;
        let state = &prepared.value["structuredContent"];
        if !prepared.ok
            || state["action"] != "launched_isolated_browser"
            || state["side_effects"]["launched_browser"] != true
            || state["side_effects"]["created_profile"] != true
            || state["lifecycle"]["process_ends_with_session"] != true
            || state["lifecycle"]["profile_persists_after_session"] != false
        {
            return Err(CoreError::invalid(
                "Driver did not attest a disposable owned browser",
            ));
        }
        let pid = state["prepared_pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|pid| *pid != 0)
            .ok_or_else(|| CoreError::invalid("owned browser PID missing"))?;
        let executable = PathBuf::from(&self.grant.identity().executable);
        let process = tokio::task::spawn_blocking({
            let executable = executable.clone();
            move || native::BrowserProcess::pin(pid, &executable)
        })
        .await
        .map_err(|e| CoreError::other(format!("browser process identity task: {e}")))??;
        // No process-name search, user profile inspection, or caller-selected HWND.
        let binding = tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let windows = tokio::task::spawn_blocking({
                    let executable = executable.clone();
                    move || native::authorized_windows(&[pid], Some(&executable))
                })
                .await
                .map_err(|e| CoreError::other(format!("browser window identity task: {e}")))??;
                for window in windows {
                    let Some(window) = window["window_id"].as_u64() else {
                        continue;
                    };
                    let bound = self
                        .browser_remote(
                            registry,
                            "get_browser_state",
                            json!({
                                "session":session,"pid":pid,"window_id":window
                            }),
                            context.clone(),
                        )
                        .await?;
                    if !bound.ok {
                        return Err(CoreError::invalid("owned browser window binding refused"));
                    }
                    let bound = &bound.value["structuredContent"];
                    if bound["binding_quality"] != "exact" || bound["mutation_allowed"] != true {
                        return Err(CoreError::invalid(
                            "owned browser requires an exact binding",
                        ));
                    }
                    let tabs = bound["tabs"]
                        .as_array()
                        .filter(|tabs| tabs.len() == 1)
                        .ok_or_else(|| {
                            CoreError::invalid("isolated browser must expose one unambiguous tab")
                        })?;
                    let target = opaque(&bound["target_id"])?;
                    let tab = opaque(&tabs[0]["tab_id"])?;
                    return Ok((window, target, tab));
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .map_err(|_| CoreError::invalid("owned browser window binding timed out"))??;
        process.ensure_alive()?;
        Ok(OwnedBrowser {
            process,
            pid,
            window: binding.0,
            target: binding.1,
            tab: binding.2,
            refs: HashMap::new(),
            tab_refs: HashMap::new(),
        })
    }

    pub(super) async fn execute_browser(
        &self,
        call: BrowserCall,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let grant = self
            .grant
            .browser()
            .ok_or_else(|| CoreError::invalid("browser grant required"))?;
        call.validate(grant)?;
        self.check_identity(None, None).await?;
        let mut browser = self.browser.lock().await;
        if browser.is_none() && call.action != "navigate" {
            return Ok(ToolOutput::failure(
                "navigate to an authorized URL before browser observation or input",
            ));
        }
        let registry = self.registry().await?;
        if browser.is_none() {
            *browser = Some(self.prepare_browser(&registry, context.clone()).await?);
        }
        let owned = browser
            .as_mut()
            .expect("prepared browser published before action");
        owned.process.ensure_alive()?;
        if call.action == "tabs" {
            return self.list_browser_tabs(&registry, owned, context).await;
        }
        if call.action == "select_tab" {
            return self
                .select_browser_tab(&registry, owned, call.tab_ref.as_deref().unwrap(), context)
                .await;
        }
        self.check_identity(Some(owned.pid), Some(owned.window))
            .await?;
        owned.process.ensure_alive()?;
        let mut args = owned.address(&self.server_name);
        let name = match call.action.as_str() {
            "navigate" => {
                owned.refs.clear();
                owned.tab_refs.clear();
                args["url"] = call.url.clone().unwrap().into();
                "browser_navigate"
            }
            "observe" => {
                owned.refs.clear();
                args["snapshot_format"] = "semantic_v2".into();
                args["include_screenshot"] = false.into();
                "get_browser_state"
            }
            "click" | "type" => {
                owned.tab_refs.clear();
                let refs = std::mem::take(&mut owned.refs);
                let Some(reference) = refs.get(call.reference.as_deref().unwrap()) else {
                    return Ok(ToolOutput::failure("browser_ref_stale: observe this tab and use a fresh authorized ref before every input"));
                };
                args["ref"] = reference.clone().into();
                if call.action == "click" {
                    args["delivery_mode"] = "background".into();
                    // Never retry a dispatched click using another route.
                    args["input_route"] = call.input_route.as_deref().unwrap_or("dom_event").into();
                    "browser_click"
                } else {
                    args["text"] = call.text.clone().unwrap().into();
                    args["replace"] = call.replace.unwrap_or(false).into();
                    "browser_type"
                }
            }
            _ => return Err(CoreError::invalid("unsupported browser action")),
        };
        let output = self.browser_remote(&registry, name, args, context).await?;
        if call.action == "observe" && output.ok {
            let state = &output.value["structuredContent"];
            let url = state["page"]["url"]
                .as_str()
                .ok_or_else(|| CoreError::invalid("browser observation omitted its live URL"))?;
            // Refuse malformed/out-of-scope evidence before returning page content.
            grant.permits(url)?;
            self.current()?;
            return owned.project_observation(state.clone());
        }
        self.current()?;
        Ok(output)
    }
}

fn opaque(value: &serde_json::Value) -> Result<String> {
    value
        .as_str()
        .filter(|value| !value.is_empty() && value.len() <= 1024)
        .map(String::from)
        .ok_or_else(|| CoreError::invalid("browser binding omitted an opaque target address"))
}
