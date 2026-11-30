//! Loopback forwarding protocol fixture. Never connects a requested remote hostname.
use super::ssh_terminal::Handler;
use russh::{
    server::{self, Session},
    Channel,
};
use tokio::io::AsyncWriteExt;
// The handler trait is implemented once in ssh_terminal.rs. These helpers keep
// protocol transport fixtures separate from terminal byte fixtures.
impl Handler {
    pub(super) async fn direct_forward(
        &mut self,
        channel: Channel<server::Msg>,
        host: &str,
        port: u32,
        reply: server::ChannelOpenHandle,
    ) -> Result<(), russh::Error> {
        if self.forward_tasks.len() >= 64 {
            reply
                .reject(russh::ChannelOpenFailure::ResourceShortage)
                .await;
            return Ok(());
        }
        self.counts
            .forward_requests
            .lock()
            .unwrap()
            .push((host.into(), port));
        reply.accept().await;
        self.forward_tasks.spawn(async move {
            let (mut read, mut write) = tokio::io::split(channel.into_stream());
            let _ = tokio::io::copy(&mut read, &mut write).await;
            let _ = write.shutdown().await;
        });
        Ok(())
    }
    pub(super) async fn remote_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, russh::Error> {
        if !address
            .parse::<std::net::IpAddr>()
            .is_ok_and(|a| a.is_loopback())
            || *port > 65535
            || self.forward_tasks.len() >= 64
        {
            return Ok(false);
        }
        let listener = match tokio::net::TcpListener::bind((address, *port as u16)).await {
            Ok(v) => v,
            Err(_) => return Ok(false),
        };
        *port = u32::from(listener.local_addr().unwrap().port());
        let token = tokio_util::sync::CancellationToken::new();
        self.forward_listeners
            .insert((address.into(), *port), token.clone());
        let handle = session.handle();
        let address = address.to_string();
        let port = *port;
        self.forward_tasks.spawn(async move{
            let mut streams=tokio::task::JoinSet::new();
            loop{tokio::select!{
                _=token.cancelled()=>break,
                connection=listener.accept()=>{
                    let Ok((mut socket,origin))=connection else{break;};
                    if streams.len()>=16{continue;}
                    let handle=handle.clone();let address=address.clone();let cancel=token.clone();
                    streams.spawn(async move{tokio::select!{
                        _=cancel.cancelled()=>{},
                        _=async{if let Ok(channel)=handle.channel_open_forwarded_tcpip(address,port,origin.ip().to_string(),u32::from(origin.port())).await{let mut channel=channel.into_stream();let _=tokio::io::copy_bidirectional(&mut socket,&mut channel).await;}}=>{},
                    }});
                },
                _=streams.join_next(),if !streams.is_empty()=>{},
            }}
        });
        Ok(true)
    }
    pub(super) fn cancel_forward(&mut self, address: &str, port: u32) -> bool {
        if let Some(cancel) = self.forward_listeners.remove(&(address.into(), port)) {
            cancel.cancel();
            true
        } else {
            false
        }
    }
}
