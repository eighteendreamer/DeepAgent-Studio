use super::*;

#[tokio::test]
async fn success_body_budget_is_enforced_before_any_sse_decoder() {
    for (size, rejected) in [(4usize, false), (5, true)] {
        let state = Arc::new(Mutex::new(Attempt::default()));
        let response = Response::from(http::Response::new(reqwest_sdk::Body::from(vec![
            b'x';
            size
        ])));
        let response = guard(
            response,
            state.clone(),
            4,
            std::time::Duration::from_secs(1),
        );
        assert_eq!(response.bytes().await.is_err(), rejected);
        assert_eq!(state.lock().unwrap().too_large, rejected);
    }
}

#[test]
fn json_request_budget_uses_encoded_bytes_before_network_send() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    for (size, accepted) in [(4usize, true), (5, false)] {
        let request = reqwest_sdk::Client::new()
            .post("http://127.0.0.1/")
            .body(vec![b'x'; size])
            .build()
            .unwrap();
        assert_eq!(request_within_budget(&request, 4), accepted);
    }
}

#[test]
fn request_size_reports_encoded_body_without_headers_or_credentials() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let request = reqwest_sdk::Client::new()
        .post("http://127.0.0.1/")
        .header("authorization", "Bearer secret-canary")
        .body("payload")
        .build()
        .unwrap();
    assert_eq!(request_size(&request), Some(7));
}

#[tokio::test]
async fn guard_records_response_bytes_and_first_chunk_timing() {
    let state = Arc::new(Mutex::new(Attempt::default()));
    let response = Response::from(http::Response::new(reqwest_sdk::Body::wrap_stream(
        futures::stream::iter([
            Ok::<_, std::io::Error>(b"abc".to_vec()),
            Ok::<_, std::io::Error>(b"de".to_vec()),
        ]),
    )));
    let response = guard(
        response,
        state.clone(),
        64,
        std::time::Duration::from_secs(1),
    );
    let body = response.bytes().await.unwrap();
    assert_eq!(&body[..], b"abcde");
    let state = state.lock().unwrap();
    assert_eq!(state.response_bytes, 5);
    assert!(state.first_byte_ms.is_some());
    assert_eq!(state.receipt().error_kind, None);
}
