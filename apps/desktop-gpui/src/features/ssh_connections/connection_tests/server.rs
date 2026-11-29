//! Loopback-only russh fixture. No credentials, sockets or files from a real host.
use russh::{
    server::{self, Auth, Session},
    Channel, ChannelId, MethodKind, MethodSet,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

pub struct Server {
    pub port: u16,
    pub channels: Arc<AtomicUsize>,
    pub answers: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}
struct Handler {
    mfa: bool,
    channels: Arc<AtomicUsize>,
    answers: Arc<AtomicUsize>,
}
impl server::Handler for Handler {
    type Error = russh::Error;
    async fn auth_none(&mut self, _: &str) -> Result<Auth, Self::Error> {
        let mut methods = vec![MethodKind::Password, MethodKind::PublicKey];
        if self.mfa {
            methods.push(MethodKind::KeyboardInteractive);
        }
        Ok(Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(methods.as_slice())),
            partial_success: false,
        })
    }
    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        if self.mfa {
            Ok(Auth::Reject {
                proceed_with_methods: Some(MethodSet::from(
                    [MethodKind::KeyboardInteractive].as_slice(),
                )),
                partial_success: true,
            })
        } else {
            Ok(if password == "fixture-only-secret" {
                Auth::Accept
            } else {
                Auth::reject()
            })
        }
    }
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _: &str,
        _: &str,
        response: Option<server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        match response {
            None => Ok(Auth::Partial {
                name: "测试双因素认证".into(),
                instructions: "仅本机测试".into(),
                prompts: vec![
                    ("Verification code".into(), false),
                    ("Device label".into(), true),
                ]
                .into(),
            }),
            Some(response) => {
                let values = response.map(|v| v.to_vec()).collect::<Vec<_>>();
                self.answers.fetch_add(1, Ordering::SeqCst);
                Ok(if values == [b"123456".to_vec(), b"fixture".to_vec()] {
                    Auth::Accept
                } else {
                    Auth::reject()
                })
            }
        }
    }
    async fn auth_publickey_offered(
        &mut self,
        _: &str,
        _: server::PublicKeyOffer<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }
    async fn auth_publickey(
        &mut self,
        _: &str,
        _: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        _: Channel<server::Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.fetch_add(1, Ordering::SeqCst);
        reply.accept().await;
        Ok(())
    }
    async fn exec_request(
        &mut self,
        _: ChannelId,
        _: &[u8],
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        panic!("Remote connect must not execute a command")
    }
}
impl Server {
    pub async fn start(mfa: bool) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let channels = Arc::new(AtomicUsize::new(0));
        let answers = Arc::new(AtomicUsize::new(0));
        let key =
            russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519)
                .unwrap();
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: std::time::Duration::ZERO,
            auth_rejection_time_initial: Some(std::time::Duration::ZERO),
            ..Default::default()
        });
        let (count, auth) = (channels.clone(), answers.clone());
        let task = tokio::spawn(async move {
            let mut sessions = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    result=listener.accept()=>{
                        let Ok((stream,_))=result else {break;};
                        let handler=Handler{mfa,channels:count.clone(),answers:auth.clone()};
                        let config=config.clone();
                        sessions.spawn(async move {if let Ok(session)=server::run_stream(config,stream,handler).await {let _=session.await;}});
                    },
                    _=sessions.join_next(),if !sessions.is_empty()=>{}
                }
            }
        });
        Self {
            port,
            channels,
            answers,
            task,
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
