use super::*;

pub(super) struct Owner {
    pub backend: Arc<dyn TerminalSessionBackend>,
    pub session: TerminalSession,
    pub lease: TerminalInputLease,
}
pub(super) async fn run(
    owner: Owner,
    commands: Receiver<Command>,
    send: Sender<Event>,
    stop: CancellationToken,
    renewal_every: Duration,
) {
    let Owner {
        backend,
        session,
        mut lease,
    } = owner;
    if stop.is_cancelled() {
        cleanup(&*backend, &session, &lease, &send).await;
        return;
    }
    let published = tokio::select! {_=stop.cancelled()=>false,result=send.send(Event::Started(session.clone()))=>result.is_ok()};
    if !published {
        cleanup(&*backend, &session, &lease, &send).await;
        return;
    }
    let reading_stop = stop.child_token();
    let mut reading = true;
    let mut state = State::Running;
    status(&send, state, None, &stop).await;
    let mut reader = tokio::spawn(output::read(
        backend.clone(),
        session.clone(),
        send.clone(),
        reading_stop.clone(),
    ));
    let mut renewal = tokio::time::interval(renewal_every);
    renewal.tick().await;
    let mut size = (session.cols, session.rows);
    let mut pending_size: Option<(u16, u16)> = None;
    let mut resize_due = None;
    loop {
        let distant = tokio::time::Instant::now() + Duration::from_secs(86400);
        tokio::select! {
            biased;
            _=stop.cancelled()=>break,
            result=&mut reader,if reading=> {
                reading=false;
                match result {
                    Ok(Ok(()))=>{state=State::Exited;status(&send,state,None,&stop).await;},
                    other=>{state=State::Failed;status(&send,state,Some(match other {Ok(Err(e))=>e,Err(e)=>format!("终端读取任务失败：{e}"),_=>unreachable!()}),&stop).await;}
                }
            },
            _=renewal.tick(),if reading=>{
                if let Err(e)=backend.renew(&session,&lease).await {
                    state=State::ControlLost;status(&send,state,Some(format!("终端输入租约失效：{e}")),&stop).await;
                }
            },
            _=tokio::time::sleep_until(resize_due.unwrap_or(distant)),if resize_due.is_some()=>{
                resize_due=None;
                if let Some(next)=pending_size.take() {
                    if next!=size && state==State::Running {
                        match backend.resize(&session,&lease,next.0,next.1).await {
                            Ok(())=>size=next,
                            Err(e)=>{state=State::ControlLost;status(&send,state,Some(e.to_string()),&stop).await;}
                        }
                    }
                }
            },
            command=commands.recv()=>{
                let Ok(command)=command else {break;};
                if let Command::Resize(cols,rows)=command {
                    pending_size=Some((cols,rows));resize_due=Some(tokio::time::Instant::now()+Duration::from_millis(80));continue;
                }
                let old_state=state;
                let control=matches!(&command,Command::Lock(_)|Command::Unlock(_)|Command::Takeover);
                let result=match command {
                    Command::Takeover if reading=>{
                        match backend.takeover(&session,TerminalInputHolder::User).await {
                            Ok(next)=>{lease=next;backend.lock_status(&session).await.map(|locked|state=if locked.is_some() {State::Locked} else {State::Running})},
                            Err(e)=>Err(e)
                        }
                    },
                    Command::Lock(password) if state==State::Running=>backend.lock(&session,&lease,&password,false).await.map(|_|state=State::Locked),
                    Command::Unlock(password) if state==State::Locked=>backend.unlock(&session,&lease,&password).await.map(|_|state=State::Running),
                    Command::Write(input) if state==State::Running=>write(&*backend,&session,&lease,&input.bytes).await,
                    _=>{status(&send,state,Some("当前终端不可输入，请检查锁定或输入所有权".into()),&stop).await;continue;}
                };
                match result {
                    Ok(())=>{if state!=old_state {status(&send,state,None,&stop).await;}},
                    Err(e)=>{
                        // Wrong unlock password must not silently claim control or unlock.
                        state=match &e {
                            deepagent_terminal::TerminalError::InvalidLease=>State::ControlLost,
                            deepagent_terminal::TerminalError::Locked=>State::Locked,
                            _ if control=>state,
                            _=>State::Failed,
                        };
                        status(&send,state,Some(e.to_string()),&stop).await;
                    }
                }
            }
        }
    }
    reading_stop.cancel();
    if reading {
        let _ = reader.await;
    }
    cleanup(&*backend, &session, &lease, &send).await;
}
async fn cleanup(
    backend: &dyn TerminalSessionBackend,
    session: &TerminalSession,
    lease: &TerminalInputLease,
    send: &Sender<Event>,
) {
    match backend.close(session, lease).await {
        Ok(()) => {
            let _ = send.try_send(Event::State(State::Closed, None));
        }
        Err(error) => {
            eprintln!("native SSH terminal scoped cleanup failed: {error}");
            let _ = send.try_send(Event::State(
                State::Failed,
                Some(format!("关闭终端失败：{error}")),
            ));
        }
    }
}

async fn write(
    backend: &dyn TerminalSessionBackend,
    session: &TerminalSession,
    lease: &TerminalInputLease,
    bytes: &[u8],
) -> deepagent_terminal::TerminalResult<()> {
    for chunk in bytes.chunks(INPUT_BATCH) {
        backend.write(session, lease, chunk).await?;
    }
    Ok(())
}
