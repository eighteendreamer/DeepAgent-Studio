mod support;

use deepagent_ssh::{RemoteRequireRequest, SshService};
use std::sync::Arc;

#[tokio::test]
async fn requested_commands_are_checked_on_the_host_even_when_absent_or_stale_in_inventory() {
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        let server = support::SshServer::start("127.0.0.1").await;
        let data = tempfile::tempdir().unwrap();
        let trust = data.path().join("known_hosts");
        server.write_trust(&trust);
        let service = SshService::new(data.path().into()).with_host_key_store(Arc::new(
            deepagent_ssh::SshHostKeyStore::new(Arc::new(
                deepagent_persistence::Database::open_in_memory().unwrap(),
            )),
        ));
        let connection = server.create(&service, Some(&trust)).await;
        let _handle = service.connect(&connection.id).await.unwrap();
        server.counts.exec_replies.write().unwrap().extend([
            ("set +e".into(), 0, "__os__=Linux\n__user__=root\ncmd:python3=0\npkg:apt=1\n".into(), String::new()),
            ("# requested commands".into(), 0, "__cwd__=/fixture\ncmd:antiword=1\ncmd:libreoffice=1\ncmd:python3=1\ncmd:MissingCase=0\n".into(), String::new()),
        ]);
        for _ in 0..2 {
            let result = service.remote_require(&connection.id, RemoteRequireRequest {
                commands: vec!["antiword".into(), "libreoffice".into(), "python3".into(), "MissingCase".into()],
                ..Default::default()
            }).await.unwrap();
            assert_eq!(result.missing_commands, ["MissingCase"], "inventory absence is not host absence");
            assert_eq!(result.probe.commands.get("antiword"), Some(&true));
        }
        let commands = server.counts.executed_commands.read().unwrap().clone();
        assert_eq!(commands.iter().filter(|cmd| cmd.starts_with("# requested commands")).count(), 2,
            "explicit dependency checks must refresh command availability despite the cached base inventory");
        assert!(commands.iter().any(|cmd| cmd.contains("'MissingCase'")));
        // A failed lookup must be an error, never silently mark every requested
        // command as missing and suggest an unnecessary installation.
        server.counts.exec_replies.write().unwrap()[1] = (
            "# requested commands".into(), 2, String::new(), "lookup unavailable".into(),
        );
        let error = service.remote_require(&connection.id, RemoteRequireRequest {
            commands: vec!["antiword".into()], ..Default::default()
        }).await.unwrap_err();
        assert!(error.to_string().contains("lookup unavailable"));
        server.counts.exec_replies.write().unwrap().push((
            "apt-get install -y antiword".into(), 100,
            "Reading package lists...\n".into(), "E: Unable to locate package antiword\n".into(),
        ));
        let failed_install = service.remote_install(&connection.id, deepagent_ssh::RemoteInstallRequest {
            package_manager: Some("apt".into()), commands: vec![], runtimes: vec![],
            packages: vec!["antiword".into()], update_index: false,
        }).await.expect("package manager failure must retain its execution receipt");
        assert!(!failed_install.ok);
        assert_eq!(failed_install.commands_run, ["apt-get install -y antiword"]);
        assert!(failed_install.stdout.contains("Reading package lists"));
        assert!(failed_install.stderr.contains("Unable to locate package antiword"));
        assert!(failed_install.installed_packages.is_empty());
        service.disconnect(&connection.id).await.unwrap();
    }).await.expect("isolated SSH fixture must finish");
}
