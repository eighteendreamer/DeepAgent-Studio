use deepagent_models::{sdk::SdkRuntime, TransportTimeouts};

// Keep this test in its own process. No other test should initialize TLS first.
#[test]
fn sdk_clients_can_be_built_in_either_order_without_global_setup() {
    let client = || reqwest_sdk::Client::builder().https_only(true).no_proxy();
    client().build().expect("standalone SDK client");
    SdkRuntime::new(client(), TransportTimeouts::default()).expect("shared SDK runtime");
    client().build().expect("subsequent SDK client");
}
