use super::*;

pub(super) async fn read(
    backend: Arc<dyn TerminalSessionBackend>,
    session: TerminalSession,
    send: Sender<Event>,
    stop: CancellationToken,
) -> Result<(), String> {
    // Register before first read so no wakeup can fall between the two.
    let mut subscription = tokio::select! {_=stop.cancelled()=>return Ok(()),result=backend.subscribe_output(&session)=>result.map_err(|e|e.to_string())?};
    let mut revision = 0;
    let mut cursor = 0;
    loop {
        if stop.is_cancelled() {
            return Ok(());
        }
        let chunk = tokio::select! {_=stop.cancelled()=>return Ok(()),result=backend.read(&session,cursor)=>result.map_err(|e|e.to_string())?};
        if chunk.cursor < cursor
            || (!chunk.truncated && chunk.cursor - cursor != chunk.data.len() as u64)
        {
            return Err("终端输出游标不连续".into());
        }
        let (next, eof, has_data) = (chunk.cursor, chunk.eof, !chunk.data.is_empty());
        if has_data || chunk.truncated || eof {
            let (ack, received) = async_channel::bounded(1);
            tokio::select! {
                _=stop.cancelled()=>return Ok(()),
                result=send.send(Event::Output(chunk,ack))=>result.map_err(|_|"终端视图已释放".to_string())?,
            }
            tokio::select! {
                _=stop.cancelled()=>return Ok(()),
                result=received.recv()=>result.map_err(|_|"终端解析未确认".to_string())??,
            }
            // Only the native parser's ACK advances this UI replay cursor.
            cursor = next;
        }
        if eof {
            return Ok(());
        }
        if has_data {
            tokio::task::yield_now().await;
            continue;
        }
        tokio::select! {
            _=stop.cancelled()=>return Ok(()),
            notice=subscription.wait_after(revision,Duration::from_millis(250))=>{
                revision=notice.revision;
            }
        }
    }
}
