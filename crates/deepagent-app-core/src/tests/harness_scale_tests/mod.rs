//! Offline scale probes with synthetic inputs, in-memory SQLite and mock transports.
mod catalog;
mod execution;
mod requests;

use crate::tool_manifest::{
    build_visible_tool_schemas, deferred_tools_announcement, prepare_tool_manifest,
    DiscoveredToolSet,
};
use catalog::Catalog;
use deepagent_builtins::ToolSearchMode;
use deepagent_core::error::Result;
use deepagent_mcp::{McpClient, McpRegistry};
use deepagent_persistence::Database;
use deepagent_tools::{PermissionSet, ToolRegistry};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc, time::Instant};

async fn catalog_case(kind: Catalog, n: usize) {
    let mut registry = ToolRegistry::new();
    let mut sections = BTreeMap::new();
    let start = Instant::now();
    if let Some((key, block)) = kind.register(n, &mut registry).await {
        sections.insert(key, Some(block));
    }
    let setup_us = start.elapsed().as_micros();
    let granted = PermissionSet::developer();
    let selected: DiscoveredToolSet = Default::default();
    if matches!(kind, Catalog::Host) {
        let eager =
            build_visible_tool_schemas(&registry, &granted, ToolSearchMode::Disabled, &selected);
        assert_eq!(eager.len(), n);
        requests::first("eager", n, BTreeMap::new(), &eager);
    }
    let start = Instant::now();
    let manifest = prepare_tool_manifest(
        &mut registry,
        ToolSearchMode::Enabled,
        selected.clone(),
        0,
        &granted,
    )
    .unwrap();
    let manifest_us = start.elapsed().as_micros();
    let case = format!("{kind:?}");
    println!(
        "P4 {}",
        json!({"case":"prepare","kind":case,"n":n,"setup_us":setup_us,
        "manifest_us":manifest_us,"deferred":manifest.deferred_tool_names.len()})
    );
    if !matches!(kind, Catalog::Skills) {
        assert_eq!(manifest.deferred_tool_names.len(), n);
        assert_eq!(manifest.tools.len(), 1);
    }
    if let Some(block) = deferred_tools_announcement(&manifest.undiscovered_deferred_sources) {
        sections.insert("deepagent.deferred_tool_catalog".into(), Some(block));
    }
    requests::first(&case, n, sections, &manifest.tools);
    kind.search(n, &registry).await;
    let visible =
        build_visible_tool_schemas(&registry, &granted, ToolSearchMode::Enabled, &selected);
    assert_eq!(
        visible.len(),
        manifest.tools.len() + selected.lock().unwrap().len()
    );
    assert!(visible.len() <= manifest.tools.len() + 20);
}

#[tokio::test]
async fn offline_smoke() {
    catalog_case(Catalog::Host, 50).await;
    catalog_case(Catalog::Mcp(2), 24).await;
    catalog_case(Catalog::Skills, 24).await;
    requests::history(&[2], true);
    requests::cache_comparison().await;
    execution::run(4, 1, false, 0).await;
    execution::run(4, 4, true, 10).await;
}

#[tokio::test]
#[ignore = "explicit offline scale matrix, no provider calls"]
async fn offline_matrix() {
    for n in [50, 100, 200] {
        catalog_case(Catalog::Host, n).await;
    }
    for n in [100, 1000, 10000] {
        catalog_case(Catalog::Mcp(10), n).await;
        catalog_case(Catalog::Skills, n).await;
    }
    for servers in [50, 100] {
        catalog_case(Catalog::Mcp(servers), 1000).await;
    }
    requests::history(&[10, 50, 100], false);
    requests::history(&[100, 500, 1000], true);
    requests::cache_comparison().await;
    for n in [100, 500, 1000] {
        let (us, peak) = execution::run(n, 1, false, 0).await;
        println!("P4 {}", json!({"case":"runtime","n":n,"us":us,"peak":peak}));
    }
    execution::compare().await;
}
