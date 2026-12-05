//! Real SSH handshake and Git packets on loopback. Only the reference server
//! invokes an absolute Git executable; the production worker has an empty PATH.
use deepagent_workspace::git_sdk::network::worker_entry as network_worker_entry;
use deepagent_workspace::git_sdk::network::{
    FetchRequest, NetworkWorker, PushRequest, RemoteCredential, SshHostRequest,
};
use russh::keys::{ssh_key::PrivateKey, Algorithm};
use russh::{
    server::{self, Auth, Msg, Session},
    Channel, ChannelId,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

struct Handler {
    channels: HashMap<ChannelId, Channel<Msg>>,
    root: PathBuf,
    git: PathBuf,
    user_key: String,
    authenticated: Arc<AtomicUsize>,
    commands: Arc<AtomicUsize>,
}
impl server::Handler for Handler {
    type Error = russh::Error;
    async fn auth_publickey_offered(
        &mut self,
        user: &str,
        key: server::PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(
            if user == "fixture"
                && key.public_key.fingerprint(Default::default()).to_string() == self.user_key
            {
                Auth::Accept
            } else {
                Auth::reject()
            },
        )
    }
    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        if user == "fixture"
            && key.public_key.fingerprint(Default::default()).to_string() == self.user_key
        {
            self.authenticated.fetch_add(1, Ordering::SeqCst);
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let subcommand = match command {
            b"git-upload-pack '/fixture'" => "upload-pack",
            b"git-receive-pack '/fixture'" => "receive-pack",
            _ => {
                session.channel_failure(id)?;
                session.close(id)?;
                return Ok(());
            }
        };
        self.commands.fetch_add(1, Ordering::SeqCst);
        session.channel_success(id)?;
        let stream = self.channels.remove(&id).unwrap().into_stream();
        let root = self.root.clone();
        let git = self.git.clone();
        let handle = session.handle();
        tokio::spawn(async move {
            use std::process::Stdio;
            use tokio::io::{copy, split};
            let mut command = tokio::process::Command::new(git);
            command
                .arg(subcommand)
                .arg(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            let mut child = command.spawn().unwrap();
            let mut input = child.stdin.take().unwrap();
            let mut output = child.stdout.take().unwrap();
            let (mut reader, mut writer) = split(stream);
            let incoming = tokio::spawn(async move {
                let _ = copy(&mut reader, &mut input).await;
            });
            let outgoing = tokio::spawn(async move {
                let _ = copy(&mut output, &mut writer).await;
            });
            let status = child.wait().await.unwrap();
            outgoing.await.unwrap();
            incoming.abort();
            let _ = handle
                .exit_status_request(id, status.code().unwrap_or(1) as u32)
                .await;
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        });
        Ok(())
    }
}

fn main() {
    if network_worker_entry() {
        return;
    }
    #[cfg(windows)]
    std::env::set_var(
        "SSH_AUTH_SOCK",
        format!(r"\\.\pipe\deepagent-git-acceptance-{}", std::process::id()),
    );
    tokio::runtime::Runtime::new().unwrap().block_on(exercise());
}

async fn exercise() {
    let root = tempfile::tempdir().unwrap();
    let bare = git2::Repository::init_bare(root.path().join("remote.git")).unwrap();
    bare.set_head("refs/heads/main").unwrap();
    bare.config()
        .unwrap()
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|p| p.join(if cfg!(windows) { "git.exe" } else { "git" }))
        .find(|p| p.is_file())
        .expect("reference server Git");
    let host = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let host_pin = host
        .public_key()
        .fingerprint(Default::default())
        .to_string();
    let user = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    #[cfg(windows)]
    let (agent, signed) = start_agent(user.clone());
    let key_path = root.path().join("fixture-key");
    std::fs::write(
        &key_path,
        user.to_openssh(Default::default()).unwrap().as_bytes(),
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("ssh://fixture@{}/fixture", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let commands = Arc::new(AtomicUsize::new(0));
    let server_count = count.clone();
    let server_commands = commands.clone();
    let config = Arc::new(server::Config {
        keys: vec![host],
        auth_rejection_time_initial: Some(Duration::ZERO),
        auth_rejection_time: Duration::ZERO,
        ..Default::default()
    });
    let bare_path = bare.path().to_owned();
    let user_key = user
        .public_key()
        .fingerprint(Default::default())
        .to_string();
    let task = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let handler = Handler {
                channels: HashMap::new(),
                root: bare_path.clone(),
                git: git.clone(),
                user_key: user_key.clone(),
                authenticated: server_count.clone(),
                commands: server_commands.clone(),
            };
            let config = config.clone();
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, handler).await {
                    let _ = session.await;
                }
            });
        }
    });
    let result = tokio::task::spawn_blocking(move || {
        let repo = git2::Repository::init_opts(
            root.path().join("client"),
            git2::RepositoryInitOptions::new()
                .initial_head("main")
                .external_template(false),
        )
        .unwrap();
        repo.remote("origin", &endpoint).unwrap();
        std::fs::write(repo.workdir().unwrap().join("file.txt"), "SSH fixture\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("file.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let oid = repo
            .commit(
                Some("HEAD"),
                &signature,
                &signature,
                "SSH fixture",
                &tree,
                &[],
            )
            .unwrap();
        let worker = NetworkWorker::current(Duration::from_secs(15)).unwrap();
        let observed = worker
            .ssh_host(
                &SshHostRequest::new(repo.workdir().unwrap().into(), endpoint.clone()).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap();
        assert_eq!(observed.fingerprint, host_pin);
        assert_eq!(
            count.load(Ordering::SeqCst),
            0,
            "host observation must not authenticate"
        );
        let mut push = PushRequest::new(
            repo.workdir().unwrap().into(),
            "origin".into(),
            "main".into(),
        )
        .unwrap();
        push.credential = Some(
            RemoteCredential::ssh(
                endpoint.clone(),
                "fixture".into(),
                Some(key_path.clone()),
                "".into(),
                "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
            )
            .unwrap(),
        );
        let rejected = worker
            .push(&push, &AtomicBool::new(false))
            .unwrap_err()
            .to_string();
        assert!(rejected.contains("host key"), "{rejected}");
        assert_eq!(commands.load(Ordering::SeqCst), 0);
        push.credential = Some(
            RemoteCredential::ssh(
                endpoint.clone(),
                "fixture".into(),
                Some(key_path.clone()),
                "".into(),
                host_pin.clone(),
            )
            .unwrap(),
        );
        worker.push(&push, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            git2::Repository::open_bare(bare.path())
                .unwrap()
                .find_reference("refs/heads/main")
                .unwrap()
                .target(),
            Some(oid)
        );
        let mut fetch = FetchRequest::new(repo.workdir().unwrap().into(), false);
        fetch.credentials.insert(
            "origin".into(),
            RemoteCredential::ssh(
                endpoint.clone(),
                "fixture".into(),
                Some(key_path),
                "".into(),
                host_pin.clone(),
            )
            .unwrap(),
        );
        worker.fetch(&fetch, &AtomicBool::new(false)).unwrap();
        assert!(count.load(Ordering::SeqCst) >= 2);
        #[cfg(windows)]
        {
            fetch.credentials.insert(
                "origin".into(),
                RemoteCredential::ssh(endpoint, "fixture".into(), None, String::new(), host_pin)
                    .unwrap(),
            );
            worker.fetch(&fetch, &AtomicBool::new(false)).unwrap();
            assert!(
                signed.load(Ordering::SeqCst) > 0,
                "native Windows Agent must actually sign authentication"
            );
            agent.abort();
        }
    })
    .await;
    task.abort();
    result.unwrap();
    println!("Native SSH host observation, wrong-key rejection, Ed25519 private key authentication, Windows Agent signing, push and fetch passed without a Git client in the worker.");
}

#[cfg(windows)]
fn start_agent(key: PrivateKey) -> (tokio::task::JoinHandle<()>, Arc<AtomicUsize>) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let path = std::env::var("SSH_AUTH_SOCK").unwrap();
    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&path)
        .unwrap();
    let signed = Arc::new(AtomicUsize::new(0));
    let count = signed.clone();
    let task = tokio::spawn(async move {
        let mut server = server;
        loop {
            server.connect().await.unwrap();
            let connection = server;
            server = ServerOptions::new().create(&path).unwrap();
            let key = key.clone();
            let count = count.clone();
            tokio::spawn(async move {
                serve_agent(connection, key, count).await;
            });
        }
    });
    (task, signed)
}

#[cfg(windows)]
async fn serve_agent(
    mut stream: tokio::net::windows::named_pipe::NamedPipeServer,
    key: PrivateKey,
    signed: Arc<AtomicUsize>,
) {
    use russh::keys::{
        signature::Signer,
        ssh_encoding::{Decode, Encode},
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    while let Ok(length) = stream.read_u32().await {
        assert!((1..8192).contains(&length));
        let mut request = vec![0; length as usize];
        if stream.read_exact(&mut request).await.is_err() {
            break;
        }
        let mut response = Vec::new();
        match request[0] {
            11 => {
                response.push(12);
                1u32.encode(&mut response).unwrap();
                key.public_key()
                    .to_bytes()
                    .unwrap()
                    .encode(&mut response)
                    .unwrap();
                "fixture".encode(&mut response).unwrap();
            }
            13 => {
                let mut cursor = &request[1..];
                let blob = Vec::<u8>::decode(&mut cursor).unwrap();
                let data = Vec::<u8>::decode(&mut cursor).unwrap();
                assert_eq!(blob, key.public_key().to_bytes().unwrap());
                let signature: russh::keys::ssh_key::Signature =
                    key.key_data().try_sign(&data).unwrap();
                let mut encoded = Vec::new();
                signature.encode(&mut encoded).unwrap();
                response.push(14);
                encoded.encode(&mut response).unwrap();
                signed.fetch_add(1, Ordering::SeqCst);
            }
            _ => panic!("Git client must not mutate the agent"),
        }
        if stream.write_u32(response.len() as u32).await.is_err()
            || stream.write_all(&response).await.is_err()
        {
            break;
        }
    }
}
