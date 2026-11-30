//! Real HTTP gates for the SDK production path; no external endpoint needed.
#![cfg(feature = "http")]
use deepagent_core::CoreError;
use deepagent_mcp::{
    ConfigReconnectFactory, HttpTransport, McpClient, McpServerConfig, McpTransport,
    ReconnectingTransport,
};
use deepagent_tools::ToolExecutionContext;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
const DEADLINE: Duration = Duration::from_secs(5);
struct Fixture {
    url: String,
    seen: Arc<Mutex<Vec<Value>>>,
    stop: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.cancel();
        self.task.abort();
    }
}
async fn read_request(socket: &mut tokio::net::TcpStream) -> Value {
    let mut bytes = Vec::new();
    loop {
        assert!(socket.read_buf(&mut bytes).await.unwrap() > 0);
        assert!(bytes.len() < 64 * 1024);
        if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&bytes[..end]).to_ascii_lowercase();
            let length = headers
                .lines()
                .find_map(|l| {
                    l.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if bytes.len() >= end + 4 + length {
                let body = if length > 0 {
                    serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap()
                } else {
                    Value::Null
                };
                return json!({"verb":headers.lines().next().unwrap().split_whitespace().next(),"headers":headers,"body":body});
            }
        }
    }
}
async fn reply(socket: &mut tokio::net::TcpStream, status: &str, extra: &str, body: &str) {
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
}
impl Fixture {
    async fn start(sse: bool, expire: bool) -> Self {
        Self::start_version(sse, expire, "2025-06-18").await
    }
    async fn start_version(sse: bool, expire: bool, version: &str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://localhost:{}/mcp",
            listener.local_addr().unwrap().port()
        );
        let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
        let stop = CancellationToken::new();
        let task = tokio::spawn({
            let seen = seen.clone();
            let stop = stop.clone();
            let version = version.to_owned();
            async move {
                let mut children = tokio::task::JoinSet::new();
                loop {
                    let socket = tokio::select! { _=stop.cancelled()=>break, socket=listener.accept()=>socket.unwrap().0 };
                    let seen = seen.clone();
                    let stop = stop.clone();
                    let version = version.clone();
                    children.spawn(async move {
                    let mut socket=socket;
                    let request=read_request(&mut socket).await;
                    assert!(request["headers"].as_str().unwrap().contains("authorization: bearer fixture-private-key"));
                    let (generation,effect)= {
                        let mut seen=seen.lock().unwrap();seen.push(request.clone());
                        (seen.iter().filter(|r|r["body"]["method"]=="initialize").count(),
                         seen.iter().filter(|r|r["body"]["method"]=="tools/call").count())
                    };
                    if request["verb"]=="delete" { reply(&mut socket,"204 No Content","","").await;return; }
                    if request["verb"]=="get" {
                        let data="data: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n";
                        reply(&mut socket,"200 OK","Content-Type: text/event-stream\r\n",data).await;
                        return;
                    }
                    let body=&request["body"];
                    let method=body["method"].as_str().unwrap();
                    if method!="initialize" {
                        let headers=request["headers"].as_str().unwrap();
                        assert!(headers.contains(&format!("mcp-session-id: session-{generation}")),"{method}");
                        assert!(headers.contains("mcp-protocol-version: 2025-06-18"));
                    }
                    if method.starts_with("notifications/") { reply(&mut socket,"202 Accepted","","").await;return; }
                    if method=="tools/call" && expire && effect==1 {
                        reply(&mut socket,"404 Not Found","Content-Type: text/plain\r\n","fixture-private-body").await;
                        return;
                    }
                    if method=="tools/call" && body["params"]["name"]=="hold" {
                        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n: held\n\n").await.unwrap();
                        stop.cancelled().await;return;
                    }
                    if method=="tools/call" && body["params"]["name"]=="invalid" {
                        let data=format!("data: {{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":\"SYNTHETIC_PRIVATE_SSE_BODY\"}}}}\n\n",body["id"]);
                        reply(&mut socket,"200 OK","Content-Type: text/event-stream\r\n",&data).await;
                        return;
                    }
                    let result=match method {
                        "initialize"=>json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":true}},
                            "serverInfo":{"name":"http-sdk-fixture","version":"1"},"futureInit":{"n":7},"_meta":{"private":true}}),
                        "tools/list"=>json!({"tools":[{"name":"observe","inputSchema":{"type":"object"}}]}),
                        "tools/call"=>json!({"content":[{"type":"text","text":"observed","futureText":{"n":11}}],
                            "isError":false,"_meta":{"private":true},"futureResult":{"n":13},"structuredContent":{"_meta":"business"}}),
                        "ping"=>json!({}),
                        _=>panic!("unexpected request {method}"),
                    };
                    let message=json!({"jsonrpc":"2.0","id":body["id"],"result":result}).to_string();
                    let session=if method=="initialize" { format!("Mcp-Session-Id: session-{generation}\r\n") } else { String::new() };
                    if sse {
                        // Keep POST streams open: completion must use the response
                        // frame, never require HTTP EOF. Unrelated ids are ignored.
                        let unrelated=if method=="initialize" { "" } else { "data: {\"jsonrpc\":\"2.0\",\"id\":999999,\"result\":{}}\n\n" };
                        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{session}Connection: close\r\n\r\n{unrelated}data: {message}\n\n").as_bytes()).await.unwrap();
                        stop.cancelled().await;
                    } else { reply(&mut socket,"200 OK",&format!("Content-Type: application/json\r\n{session}"),&message).await; }
                });
                }
            }
        });
        Self {
            url,
            seen,
            stop,
            task,
        }
    }
    fn config(&self) -> McpServerConfig {
        serde_json::from_value(json!({"type":"http","url":self.url,
            "headers":BTreeMap::from([("Authorization","Bearer fixture-private-key")])}))
        .unwrap()
    }
    async fn wait_method(&self, method: &str) -> Value {
        tokio::time::timeout(DEADLINE, async {
            loop {
                if let Some(request) = self
                    .seen
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|r| r["body"]["method"] == method)
                    .cloned()
                {
                    break request;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "missing {method}; seen methods: {:?}",
                self.seen
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|r| (r["verb"].clone(), r["body"]["method"].clone()))
                    .collect::<Vec<_>>()
            )
        })
    }
}
#[tokio::test]
async fn sdk_http_json_and_open_sse_preserve_evidence_sessions_auth_and_cleanup() {
    for sse in [false, true] {
        let fixture = Fixture::start(sse, false).await;
        let transport = Arc::new(HttpTransport::connect(&fixture.config()).unwrap());
        let mut changes = transport.tool_list_changes().unwrap();
        let client = McpClient::new(transport);
        tokio::time::timeout(DEADLINE, async {
            let init = client.initialize("http-sdk-test").await.unwrap();
            assert_eq!(init["futureInit"]["n"], 7);
            assert_eq!(client.initialize("http-sdk-test").await.unwrap(), init);
            assert_eq!(client.list_tools().await.unwrap().len(), 1);
            let result =
                serde_json::to_value(client.call_tool("observe", json!({})).await.unwrap())
                    .unwrap();
            assert_eq!(result["content"][0]["futureText"]["n"], 11);
            assert_eq!(result["futureResult"]["n"], 13);
            assert_eq!(result["_meta"]["private"], true);
            assert_eq!(result["structuredContent"]["_meta"], "business");
            changes.changed().await.unwrap();
            client.close().await.unwrap();
        })
        .await
        .unwrap();
        let seen = fixture.seen.lock().unwrap();
        assert_eq!(
            seen.iter()
                .filter(|r| r["body"]["method"] == "initialize")
                .count(),
            1
        );
        assert_eq!(
            seen.iter()
                .filter(|r| r["body"]["method"] == "notifications/initialized")
                .count(),
            1
        );
        assert_eq!(seen.iter().filter(|r| r["verb"] == "get").count(), 1);
        assert_eq!(
            seen.iter().filter(|r| r["verb"] == "delete").count(),
            1,
            "sse={sse}"
        );
    }
}
#[tokio::test]
async fn sdk_http_expired_session_is_not_replayed_and_next_call_recovers() {
    let fixture = Fixture::start(false, true).await;
    let config = fixture.config();
    let transport = Arc::new(
        ReconnectingTransport::new(
            Arc::new(HttpTransport::connect(&config).unwrap()),
            Arc::new(ConfigReconnectFactory::new(config, "http-sdk-test")),
        )
        .with_backoff(vec![Duration::ZERO]),
    );
    let client = McpClient::new(transport);
    tokio::time::timeout(DEADLINE, async {
        client.initialize("http-sdk-test").await.unwrap();
        let error = client
            .call_tool("observe", json!({"sequence":"first"}))
            .await
            .unwrap_err();
        assert!(
            matches!(error, CoreError::RemoteOutcomeUnknown { .. }),
            "{error}"
        );
        assert!(!error.to_string().contains("fixture-private-body"));
        assert!(
            !client
                .call_tool("observe", json!({"sequence":"next"}))
                .await
                .unwrap()
                .is_error
        );
        client.close().await.unwrap();
    })
    .await
    .unwrap();
    let seen = fixture.seen.lock().unwrap();
    let calls = seen
        .iter()
        .filter(|r| r["body"]["method"] == "tools/call")
        .collect::<Vec<_>>();
    assert_eq!(
        calls.len(),
        2,
        "SDK must not retry the expired-session action"
    );
    assert_eq!(calls[0]["body"]["params"]["arguments"]["sequence"], "first");
    assert_eq!(calls[1]["body"]["params"]["arguments"]["sequence"], "next");
    assert_eq!(
        seen.iter()
            .filter(|r| r["body"]["method"] == "initialize")
            .count(),
        2
    );
}
#[tokio::test]
async fn sdk_http_cancelled_open_sse_notifies_its_wire_id_and_preserves_shared_connection() {
    let fixture = Fixture::start(false, false).await;
    let client = Arc::new(McpClient::new(Arc::new(
        HttpTransport::connect(&fixture.config()).unwrap(),
    )));
    client.initialize("http-sdk-test").await.unwrap();
    let context = ToolExecutionContext::default();
    let cancel = context.cancellation_token();
    let call = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .call_tool_with_context("hold", json!({}), context)
                .await
        }
    });
    let issued = fixture.wait_method("tools/call").await;
    cancel.cancel();
    assert!(tokio::time::timeout(Duration::from_millis(250), call)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("cancelled"));
    let cancellation = fixture.wait_method("notifications/cancelled").await;
    assert_eq!(
        cancellation["body"]["params"]["requestId"],
        issued["body"]["id"]
    );
    client.ping().await.unwrap();
    client.close().await.unwrap();
}

#[tokio::test]
async fn sdk_http_refuses_unknown_version_before_initialized() {
    let fixture = Fixture::start_version(false, false, "2099-01-01").await;
    let client = McpClient::new(Arc::new(HttpTransport::connect(&fixture.config()).unwrap()));
    let error = tokio::time::timeout(DEADLINE, client.initialize("http-sdk-test"))
        .await
        .unwrap()
        .unwrap_err();
    assert!(!error.to_string().contains("fixture-private-key"));
    let seen = fixture.seen.lock().unwrap();
    assert_eq!(
        seen.iter()
            .filter(|r| r["body"]["method"] == "initialize")
            .count(),
        1
    );
    assert!(!seen
        .iter()
        .any(|r| r["body"]["method"] == "notifications/initialized"));
}

#[tokio::test]
async fn sdk_http_invalid_sse_does_not_echo_body_and_keeps_next_call_usable() {
    let fixture = Fixture::start(false, false).await;
    let client = McpClient::new(Arc::new(HttpTransport::connect(&fixture.config()).unwrap()));
    tokio::time::timeout(DEADLINE, async {
        client.initialize("http-sdk-test").await.unwrap();
        let error = client
            .call_tool("invalid", json!({}))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("body omitted"), "{error}");
        assert!(!error.contains("SYNTHETIC_PRIVATE_SSE_BODY"), "{error}");
        client.ping().await.unwrap();
        client.close().await.unwrap();
    })
    .await
    .unwrap();
}
