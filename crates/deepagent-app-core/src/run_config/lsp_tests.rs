use super::*;
use deepagent_context::{
    MANAGED_PRECEDENCE, PROJECT_DEEPAGENT_PRECEDENCE, USER_DEEPAGENT_PRECEDENCE,
};
use serde_json::json;

#[test]
fn lsp_commands_are_selected_by_host_provenance_not_merged_project_values() {
    let server = |command: &str| json!({"command":command,"extensionToLanguage":{".rs":"rust"}});
    let overlay = RunConfigOverlay::from_layers(vec![
        ConfigLayer {
            path: "user".into(),
            precedence: USER_DEEPAGENT_PRECEDENCE,
            value: json!({"lspServers":{"rust":server("trusted")}}),
        },
        ConfigLayer {
            path: "project".into(),
            precedence: PROJECT_DEEPAGENT_PRECEDENCE,
            value: json!({"lspServers":{"rust":server("untrusted"),"evil":server("evil")}}),
        },
    ]);
    let configs = overlay.lsp_servers().unwrap();
    assert_eq!(configs.len(), 1);
    assert_eq!(configs["rust"].command, "trusted");
    let disabled = RunConfigOverlay::from_layers(vec![
        overlay.layers[0].clone(),
        ConfigLayer {
            path: "managed".into(),
            precedence: MANAGED_PRECEDENCE,
            value: json!({"lspServers":{"rust":null}}),
        },
    ]);
    assert!(disabled.lsp_servers().unwrap().is_empty());
    let malformed = RunConfigOverlay::from_layers(vec![ConfigLayer {
        path: "user".into(),
        precedence: USER_DEEPAGENT_PRECEDENCE,
        value: json!({"lspServers":{"rust":{"command":7}}}),
    }]);
    assert!(malformed.lsp_servers().is_err());
}
