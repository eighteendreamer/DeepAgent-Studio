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
