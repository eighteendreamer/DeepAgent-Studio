use super::*;
use crate::protocol::JSONRPC_VERSION;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn read_json_request(stream: &mut tokio::net::TcpStream) -> serde_json::Value {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1024];
    let (header_end, body_length) = loop {
        let read = stream.read(&mut chunk).await.unwrap();
        assert_ne!(read, 0, "HTTP peer closed before sending request");
        bytes.extend_from_slice(&chunk[..read]);
        if let Some(header_end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&bytes[..header_end]);
            let body_length = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .expect("reqwest JSON request should have a content length");
            if bytes.len() >= header_end + 4 + body_length {
                break (header_end, body_length);
            }
        }
    };
    serde_json::from_slice(&bytes[header_end + 4..header_end + 4 + body_length]).unwrap()
}

#[tokio::test]
async fn cancellation_interrupts_http_wait_and_notifies_server() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (cancelled_tx, cancelled_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut pending_requests = Vec::new();
        let mut started_tx = Some(started_tx);
        let mut cancelled_tx = Some(cancelled_tx);
        loop {
            let (mut stream, _) = tokio::time::timeout(Duration::from_secs(2), listener.accept())
                .await
                .expect("HTTP cancellation request should arrive")
                .unwrap();
            let body = read_json_request(&mut stream).await;
            match body["method"].as_str() {
                Some("initialize") => {
                    let response=serde_json::json!({"jsonrpc":"2.0","id":body["id"],"result":{
                        "protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"http-fixture","version":"1"}}}).to_string();
                    stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",response.len()).as_bytes()).await.unwrap();
                }
                Some("notifications/initialized") => {
                    stream.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                }
                Some("tools/call") => {
                    started_tx
                        .take()
                        .expect("only one active tool request")
                        .send(body["id"].clone())
                        .unwrap();
                    pending_requests.push(stream);
                }
                Some("notifications/cancelled") => {
                    cancelled_tx
                        .take()
                        .expect("only one cancellation notification")
                        .send(body)
                        .unwrap();
                    stream
                            .write_all(
                                b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .await
                            .unwrap();
                    drop(pending_requests);
                    return;
                }
                method => panic!("unexpected MCP HTTP method: {method:?}"),
            }
        }
    });

    let transport = std::sync::Arc::new(HttpTransport::with_url(url, Vec::new()).unwrap());
    transport.initialize("http-fixture").await.unwrap();
    let context = ToolExecutionContext::default();
    let cancel = context.cancel_flag();
    let request = JsonRpcRequest::new(41, "tools/call", Some(serde_json::json!({"name":"hold"})));
    let call_transport = transport.clone();
    let call =
        tokio::spawn(async move { call_transport.send_with_context(&request, context).await });

    let wire_id = tokio::time::timeout(Duration::from_secs(1), started_rx)
        .await
        .expect("tool request should be issued")
        .unwrap();
    cancel.store(true, std::sync::atomic::Ordering::Release);

    let result = tokio::time::timeout(Duration::from_millis(200), call)
        .await
        .expect("HTTP tool wait must stop promptly")
        .unwrap();
    assert!(result.unwrap_err().to_string().contains("cancelled"));

    let notification = tokio::time::timeout(Duration::from_secs(1), cancelled_rx)
        .await
        .expect("server should receive the cancellation notification")
        .unwrap();
    assert_eq!(notification["method"], "notifications/cancelled");
    assert_eq!(notification["params"]["requestId"], wire_id);
    assert!(notification.get("id").is_none());
    server.await.unwrap();
}

#[tokio::test]
async fn initialized_notification_is_posted_without_jsonrpc_id() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let init = read_json_request(&mut stream).await;
        let result=serde_json::json!({"jsonrpc":"2.0","id":init["id"],"result":{
            "protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"fixture","version":"1"}}}).to_string();
        stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{result}",result.len()).as_bytes()).await.unwrap();
        let (mut stream, _) = listener.accept().await.unwrap();
        let body = read_json_request(&mut stream).await;
        stream
            .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        body
    });
    let transport = HttpTransport::with_url(url, Vec::new()).unwrap();
    transport.initialize("fixture").await.unwrap();
    let body = tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(body["method"], "notifications/initialized");
    assert_eq!(body["jsonrpc"], JSONRPC_VERSION);
    assert!(body.get("id").is_none());
    assert!(body.get("params").is_none());
}

#[test]
fn connect_requires_url() {
    let cfg = McpServerConfig {
        response_limit_bytes: None,
        transport: Some(crate::config::TransportType::Http),
        command: None,
        args: vec![],
        env: Default::default(),
        cwd: None,
        url: None,
        headers: Default::default(),
    };
    assert!(HttpTransport::connect(&cfg).is_err());
}

#[test]
fn connect_rejects_insecure_url() {
    let cfg = McpServerConfig {
        response_limit_bytes: None,
        transport: Some(crate::config::TransportType::Http),
        command: None,
        args: vec![],
        env: Default::default(),
        cwd: None,
        url: Some("http://evil.example.com/mcp".into()),
        headers: Default::default(),
    };
    assert!(HttpTransport::connect(&cfg).is_err());
}

async fn json_reply(
    stream: &mut tokio::net::TcpStream,
    id: serde_json::Value,
    result: serde_json::Value,
) {
    let body = serde_json::json!({"jsonrpc":"2.0","id":id,"result":result}).to_string();
    stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
}

#[tokio::test]
async fn queued_http_cancellation_never_dispatches_or_notifies_and_keeps_shared_waiter() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut transport = HttpTransport::with_url(
        format!("http://{}/mcp", listener.local_addr().unwrap()),
        vec![],
    )
    .unwrap();
    transport.config.max_concurrent_requests = 1;
    let transport = Arc::new(transport);
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let (release_tx, mut release_rx) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut held: Option<(tokio::net::TcpStream, serde_json::Value)> = None;
        let mut started = Some(started_tx);
        loop {
            let mut stream = tokio::select! {
                _=&mut release_rx,if held.is_some()=>{
                    let (mut stream,id)=held.take().unwrap();
                    json_reply(&mut stream,id,serde_json::json!({"released":true})).await;
                    continue;
                }
                socket=listener.accept()=>socket.unwrap().0,
            };
            let request = read_json_request(&mut stream).await;
            match request["method"].as_str().unwrap() {
                "initialize"=>json_reply(&mut stream,request["id"].clone(),serde_json::json!({
                    "protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"queue","version":"1"}})).await,
                "notifications/initialized"=>stream.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap(),
                "hold"=>{held=Some((stream,request["id"].clone()));started.take().unwrap().send(()).unwrap();}
                "ping"=>{json_reply(&mut stream,request["id"].clone(),serde_json::json!({})).await;return;}
                method=>panic!("queued request or its cancellation must never reach the peer: {method}"),
            }
        }
    });
    transport.initialize("queue").await.unwrap();
    let hold = tokio::spawn({
        let transport = transport.clone();
        async move { transport.send(&JsonRpcRequest::new(10, "hold", None)).await }
    });
    started_rx.await.unwrap();
    let context = ToolExecutionContext::default();
    let cancel = context.cancellation_token();
    let queued = tokio::spawn({
        let transport = transport.clone();
        async move {
            transport
                .send_with_context(&JsonRpcRequest::new(11, "never", None), context)
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        while transport.state.pending.lock().unwrap().len() < 3 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    cancel.cancel();
    let error = tokio::time::timeout(Duration::from_millis(250), queued)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.to_string(), MCP_CANCELLED_BEFORE_DISPATCH);
    tokio::time::timeout(Duration::from_secs(5), async {
        while transport.state.pending.lock().unwrap().len() != 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!hold.is_finished());
    release_tx.send(()).unwrap();
    assert_eq!(
        hold.await.unwrap().unwrap().result.unwrap()["released"],
        true
    );
    transport
        .send(&JsonRpcRequest::new(12, "ping", None))
        .await
        .unwrap();
    server.await.unwrap();
    transport.close().await.unwrap();
}
