#![allow(dead_code)]
//! Local host refs over the fixed Driver's native-window bind contract.
use super::*;

#[derive(Clone)]
pub(super) struct TabAddress {
    window: u64,
    target: String,
    tab: String,
}

impl RunLease {
    pub(super) async fn list_browser_tabs(
        &self,
        registry: &Arc<McpRegistry>,
        owned: &mut OwnedBrowser,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        owned.refs.clear();
        owned.tab_refs.clear();
        let executable = PathBuf::from(&self.grant.identity().executable);
        let pid = owned.pid;
        let windows = tokio::task::spawn_blocking(move || {
            native::authorized_windows(&[pid], Some(&executable))
        })
        .await
        .map_err(|e| CoreError::other(format!("owned browser windows task: {e}")))??;
        let grant = self
            .grant
            .browser()
            .ok_or_else(|| CoreError::invalid("browser grant required"))?;
        let mut listed = Vec::new();
        let mut refs = HashMap::new();
        for window in windows {
            let window = window["window_id"]
                .as_u64()
                .ok_or_else(|| CoreError::invalid("owned window identity missing"))?;
            self.check_identity(Some(pid), Some(window)).await?;
            let bound = self
                .browser_remote(
                    registry,
                    "get_browser_state",
                    json!({"session":self.server_name,"pid":pid,"window_id":window}),
                    context.clone(),
                )
                .await?;
            let state = &bound.value["structuredContent"];
            if !bound.ok || state["binding_quality"] != "exact" || state["mutation_allowed"] != true
            {
                return Ok(ToolOutput::failure(
                    "owned browser window could not be bound exactly",
                ));
            }
            let target = opaque(&state["target_id"])?;
            let tabs = state["tabs"]
                .as_array()
                .ok_or_else(|| CoreError::invalid("browser tab inventory missing"))?;
            for tab in tabs {
                let Some(url) = tab["url"].as_str().filter(|url| grant.permits(url).is_ok()) else {
                    continue;
                };
                let reference = format!("bt-{}", deepagent_core::id::EventId::new());
                refs.insert(
                    reference.clone(),
                    TabAddress {
                        window,
                        target: target.clone(),
                        tab: opaque(&tab["tab_id"])?,
                    },
                );
                listed.push(json!({"ref":reference,"url":url,"title":tab["title"]}));
            }
        }
        owned.process.ensure_alive()?;
        self.current()?;
        owned.tab_refs = refs;
        Ok(ToolOutput::success(json!({"tabs":listed})))
    }

    pub(super) async fn select_browser_tab(
        &self,
        registry: &Arc<McpRegistry>,
        owned: &mut OwnedBrowser,
        reference: &str,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let Some(address) = owned.tab_refs.get(reference).cloned() else {
            return Ok(ToolOutput::failure(
                "browser_tab_ref_stale: list tabs and use a fresh host tab_ref",
            ));
        };
        owned.refs.clear();
        self.check_identity(Some(owned.pid), Some(address.window))
            .await?;
        // A list is only a hint: re-prove the selected tab's live URL before committing.
        let observed = self
            .browser_remote(
                registry,
                "get_browser_state",
                json!({"session":self.server_name,"target_id":address.target,"tab_id":address.tab,
                "snapshot_format":"semantic_v2","include_screenshot":false}),
                context,
            )
            .await?;
        if !observed.ok {
            return Ok(ToolOutput::failure(
                "selected browser tab is no longer available",
            ));
        }
        let state = &observed.value["structuredContent"];
        let url = state["page"]["url"]
            .as_str()
            .ok_or_else(|| CoreError::invalid("selected tab omitted its live URL"))?;
        self.grant
            .browser()
            .ok_or_else(|| CoreError::invalid("browser grant required"))?
            .permits(url)?;
        owned.process.ensure_alive()?;
        self.current()?;
        owned.window = address.window;
        owned.target = address.target;
        owned.tab = address.tab;
        owned.tab_refs.clear();
        // Do not publish the internal validation snapshot or its Driver refs.
        Ok(ToolOutput::success(json!({"selected":true,"url":url})))
    }
}
