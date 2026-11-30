//! Loopback SSH protocol fixture; never executes a process or reads user credentials.
use russh::{
    server::{self, Auth, Session},
    Channel, ChannelId, MethodKind, MethodSet,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
#[derive(Default)]
pub struct Counts {
    pub shells: AtomicUsize,
    pub closed: AtomicUsize,
    pub received: Mutex<Vec<u8>>,
    pub sizes: Mutex<Vec<(u32, u32)>>,
    pub reject_shell: AtomicBool,
    pub delay_shell: AtomicBool,
    pub file_reads: AtomicUsize,
    pub slow_read_started: AtomicBool,
    pub directory_shells: Mutex<Vec<String>>,
    pub memory_files: Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    pub memory_dirs: Mutex<std::collections::BTreeSet<String>>,
    pub memory_modes: Mutex<std::collections::BTreeMap<String, u32>>,
    pub pause_writes: AtomicBool,
    pub writes_started: AtomicBool,
    pub forward_requests: Mutex<Vec<(String, u32)>>,
    pub shell_closed: AtomicUsize,
    pub per_channel_received: Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
}
pub struct Server {
    pub port: u16,
    pub public: String,
    pub counts: Arc<Counts>,
    task: tokio::task::JoinHandle<()>,
}
pub(super) struct Handler {
    pub(super) counts: Arc<Counts>,
    channels: std::collections::HashMap<ChannelId, Channel<server::Msg>>,
    pub(super) forward_tasks: tokio::task::JoinSet<()>,
    pub(super) forward_listeners:
        std::collections::HashMap<(String, u32), tokio_util::sync::CancellationToken>,
}
impl server::Handler for Handler {
    type Error = russh::Error;
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<server::Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.direct_forward(channel, host, port, reply).await
    }
    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, Self::Error> {
        self.remote_forward(address, port, session).await
    }
    async fn cancel_tcpip_forward(
        &mut self,
        address: &str,
        port: u32,
        _: &mut Session,
    ) -> Result<bool, Self::Error> {
        Ok(self.cancel_forward(address, port))
    }
    async fn subsystem_request(
        &mut self,
        c: ChannelId,
        name: &str,
        s: &mut Session,
    ) -> Result<(), Self::Error> {
        if name != "sftp" {
            s.channel_failure(c)?;
            return Ok(());
        }
        s.channel_success(c)?;
        let channel = self.channels.remove(&c).expect("SFTP fixture channel");
        let counts = self.counts.clone();
        tokio::spawn(async move {
            russh_sftp::server::run(channel.into_stream(), super::sftp::Files::new(counts)).await;
        });
        Ok(())
    }
    async fn auth_none(&mut self, _: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Reject {
            proceed_with_methods: Some(MethodSet::from([MethodKind::Password].as_slice())),
            partial_success: false,
        })
    }
    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == "fixture-only-secret" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        c: ChannelId,
        _: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        s: &mut Session,
    ) -> Result<(), Self::Error> {
        self.counts.sizes.lock().unwrap().push((cols, rows));
        s.channel_success(c)?;
        Ok(())
    }
    async fn shell_request(&mut self, c: ChannelId, s: &mut Session) -> Result<(), Self::Error> {
        if self.counts.reject_shell.load(Ordering::SeqCst) {
            s.channel_failure(c)?;
            return Ok(());
        }
        self.counts.shells.fetch_add(1, Ordering::SeqCst);
        if self.counts.delay_shell.load(Ordering::Acquire) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        s.channel_success(c)?;
        s.data(c, "fixture$ 中文😀\r\n".as_bytes())?;
        Ok(())
    }
    async fn window_change_request(
        &mut self,
        _: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.counts.sizes.lock().unwrap().push((cols, rows));
        Ok(())
    }
    async fn data(
        &mut self,
        c: ChannelId,
        data: &[u8],
        s: &mut Session,
    ) -> Result<(), Self::Error> {
        if !self.channels.contains_key(&c) {
            return Ok(());
        }
        self.counts
            .per_channel_received
            .lock()
            .unwrap()
            .entry(format!("{c:?}"))
            .or_default()
            .extend_from_slice(data);
        self.counts.received.lock().unwrap().extend_from_slice(data);
        match data {
            b"fixture-exit" => {
                s.data(c, ["尾部".as_bytes(), &[0xf0]].concat())?;
                s.eof(c)?;
                s.close(c)?;
            }
            b"fixture-query" => {
                s.data(c, b"\x1b[6n".as_slice())?;
            }
            b"fixture-flood" => {
                for i in 0..5000 {
                    s.data(c, format!("\r\nline {i:04} 中文 0123456789").into_bytes())?;
                }
            }
            bytes if bytes.starts_with(b"\x1b[") && bytes.ends_with(b"R") => {}
            _ => {
                s.data(c, data.to_vec())?;
            }
        }
        Ok(())
    }
    async fn channel_close(&mut self, c: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
        if self.channels.contains_key(&c) {
            self.counts.shell_closed.fetch_add(1, Ordering::SeqCst);
        }
        self.channels.remove(&c);
        self.counts.closed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn exec_request(
        &mut self,
        c: ChannelId,
        command: &[u8],
        s: &mut Session,
    ) -> Result<(), Self::Error> {
        // Recognize the existing backend's quoted directory-shell request,
        // acknowledge protocol only, and never execute a host command.
        let command = String::from_utf8_lossy(command);
        assert!(
            command.starts_with("cd -- '") && command.ends_with("&& exec \"${SHELL:-/bin/sh}\" -l")
        );
        self.counts
            .directory_shells
            .lock()
            .unwrap()
            .push(command.into_owned());
        self.counts.shells.fetch_add(1, Ordering::SeqCst);
        s.channel_success(c)?;
        s.data(c, "fixture directory$ 中文😀\r\n".as_bytes())?;
        Ok(())
    }
}
impl Server {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let key =
            russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519)
                .unwrap();
        let public = key.public_key().to_openssh().unwrap();
        let counts = Arc::new(Counts::default());
        let data = counts.clone();
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: std::time::Duration::ZERO,
            auth_rejection_time_initial: Some(std::time::Duration::ZERO),
            ..Default::default()
        });
        let task = tokio::spawn(async move {
            let mut sessions = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    result=listener.accept()=>{let Ok((stream,_))=result else {break;};let config=config.clone();let handler=Handler {counts:data.clone(),channels:Default::default(),forward_tasks:tokio::task::JoinSet::new(),forward_listeners:Default::default()};sessions.spawn(async move {if let Ok(session)=server::run_stream(config,stream,handler).await {let _=session.await;}});},
                    _=sessions.join_next(),if !sessions.is_empty()=>{}
                }
            }
        });
        Self {
            port,
            public,
            counts,
            task,
        }
    }
    pub fn seed(
        &self,
        services: &crate::backend::Services,
        dir: &std::path::Path,
    ) -> deepagent_ssh::SshConnectionDto {
        let known = dir.join("known_hosts");
        std::fs::write(
            &known,
            format!("[127.0.0.1]:{} {}\n", self.port, self.public),
        )
        .unwrap();
        let request=serde_json::from_value(serde_json::json!({"name":"本机终端夹具","host":"127.0.0.1","port":self.port,"username":"fixture","auth_type":"password","password":"fixture-only-secret","known_hosts_path":known})).unwrap();
        crate::backend::connections::save(services, None, request).unwrap()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
