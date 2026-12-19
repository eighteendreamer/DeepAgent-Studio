use super::*;
use deepagent_core::clock::FixedClock;
use deepagent_mcp::protocol::{JsonRpcRequest, JsonRpcResponse};
use deepagent_mcp::{McpToolAdapter, McpTransport};
use deepagent_runtime::{
    Agent, AgentDecision, Observation, RunOutcome, RuntimeConfig, RuntimeEngine,
};
use deepagent_session::Session;
use deepagent_tools::ToolInvocation;
use deepagent_tracing::metrics::Metrics;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

// In-process JSON-RPC peer. Only the parallel experiment injects I/O latency.
#[derive(Default)]
struct Peer {
    delay_ms: u64,
    active: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
}

#[async_trait::async_trait]
impl McpTransport for Peer {
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        let result = match request.method.as_str() {
            "tools/list" => json!({"tools":[{
                "name":"lookup", "inputSchema":{"type":"object","properties":{"row":{"type":"integer"}},"required":["row"]},
                "annotations":{"readOnlyHint":true,"destructiveHint":false}
            }]}),
            "tools/call" => {
                self.calls.fetch_add(1, Relaxed);
                self.peak
                    .fetch_max(self.active.fetch_add(1, Relaxed) + 1, Relaxed);
                if self.delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
                }
                self.active.fetch_sub(1, Relaxed);
                let row = request.params.as_ref().unwrap()["arguments"]["row"]
                    .as_u64()
                    .unwrap();
                json!({"content":[{"type":"text","text":format!("row-{row}.")}]})
            }
            method => panic!("unexpected method {method}"),
        };
        Ok(JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: request.id,
            result: Some(result),
            error: None,
        })
    }
}

struct Script {
    tool: String,
    count: usize,
    batch: usize,
    received: usize,
}

#[async_trait::async_trait]
impl Agent for Script {
    async fn think(&mut self, step: usize, last: &[Observation]) -> Result<AgentDecision> {
        assert_eq!(last.len(), if step == 0 { 0 } else { self.batch });
        for result in last {
            let n = self.received;
            assert!(result.ok, "{:?}", result.output);
            assert_eq!(result.call_id.as_ref().unwrap(), &format!("c{n}"));
            assert!(result.output.to_string().contains(&format!("row-{n}.")));
            self.received += 1;
        }
        if self.received == self.count {
            return Ok(AgentDecision::Complete("done".into()));
        }
        let calls = (self.received..self.received + self.batch)
            .map(|n| ToolInvocation::new(&self.tool, json!({"row":n})).with_id(format!("c{n}")))
            .collect();
        Ok(AgentDecision::CallTools(calls))
    }
}

pub(super) async fn run(
    count: usize,
    batch: usize,
    parallel: bool,
    delay_ms: u64,
) -> (u128, usize) {
    assert_eq!(count % batch, 0);
    let peer = Arc::new(Peer {
        delay_ms,
        ..Default::default()
    });
    let mut servers = McpRegistry::new();
    servers
        .register("fixture", Arc::new(McpClient::new(peer.clone())))
        .await
        .unwrap();
    let remote = servers.all_tools().remove(0);
    let mut script = Script {
        tool: remote.namespaced_name.clone(),
        count,
        batch,
        received: 0,
    };
    let adapter = McpToolAdapter::new(remote, Arc::new(servers));
    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(if parallel {
            adapter.with_parallel_read()
        } else {
            adapter
        }))
        .unwrap();
    let db = Database::open_in_memory().unwrap();
    let clock = FixedClock::new(1);
    let mut session = Session::create(&db, &clock, None).unwrap();
    let task = session.create_task("offline lookup").unwrap();
    let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default());
    let start = Instant::now();
    let outcome = engine.run(&mut session, task, &mut script).await.unwrap();
    let elapsed = start.elapsed().as_micros();
    assert_eq!(outcome, RunOutcome::Completed("done".into()));
    assert_eq!(script.received, count);
    assert_eq!(session.state().tool_calls_completed, count);
    assert_eq!(peer.calls.load(Relaxed), count);
    let peak = peer.peak.load(Relaxed);
    if parallel {
        assert!(peak > 1);
    } else {
        assert_eq!(peak, 1);
    }
    (elapsed, peak)
}

pub(super) async fn compare() {
    let mut times = [vec![], vec![]];
    let mut peaks = [0; 2];
    for round in 0..5 {
        for i in [round % 2, 1 - round % 2] {
            let (us, peak) = run(8, 8, i == 1, 20).await;
            times[i].push(us);
            peaks[i] = peaks[i].max(peak);
        }
    }
    let [serial, parallel] = times.map(|mut v| {
        v.sort_unstable();
        v[2]
    });
    println!(
        "P4 {}",
        json!({"case":"parallel","batch":8,"delay_ms":20,"samples":5,
        "serial_median_us":serial,"parallel_median_us":parallel,"peak":peaks,
        "speedup":serial as f64/parallel as f64})
    );
}
