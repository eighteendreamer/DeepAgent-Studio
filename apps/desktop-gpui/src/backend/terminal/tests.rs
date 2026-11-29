use super::*;
mod native_fixture;
mod scripted;
#[tokio::test]
async fn renewal_failure_requires_explicit_control_and_shutdown_does_not_wait_for_output() {
    tokio::time::timeout(Duration::from_secs(2), async {
        let backend = Arc::new(scripted::Scripted::new(vec![]));
        let session = scripted::session();
        let lease = TerminalInputLease {
            lease_id: "fixture".into(),
            session_id: session.session_id.clone(),
            run_id: session.run_id.clone(),
            holder: TerminalInputHolder::User,
            epoch: 1,
        };
        let (_commands, receive) = async_channel::bounded(2);
        let (send, events) = async_channel::bounded(2);
        let stop = CancellationToken::new();
        let task = tokio::spawn(controls::run(
            controls::Owner {
                backend: backend.clone(),
                session,
                lease,
            },
            receive,
            send,
            stop.clone(),
            Duration::from_millis(5),
        ));
        wait_state(&events, State::ControlLost).await;
        assert!(backend.renewals.load(Ordering::Acquire) > 0);
        stop.cancel();
        task.await.unwrap();
        assert_eq!(backend.closed.load(Ordering::Acquire), 1);
    })
    .await
    .unwrap();
}
#[test]
fn bounded_input_reservations_release_on_reject_and_drop() {
    let budget = Arc::new(AtomicUsize::new(0));
    let a = reserve(vec![0; INPUT_BATCH], &budget, INPUT_BATCH).unwrap();
    assert!(reserve(vec![0; INPUT_BATCH + 1], &budget, INPUT_BATCH).is_err());
    let b = reserve(vec![0; INPUT_QUEUE - INPUT_BATCH], &budget, INPUT_QUEUE).unwrap();
    assert!(reserve(vec![0], &budget, INPUT_BATCH).is_err());
    drop(a);
    drop(b);
    assert_eq!(budget.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn output_waits_for_parser_ack_then_drains_gap_and_eof() {
    let backend = Arc::new(scripted::Scripted::new(vec![
        TerminalReadChunk {
            cursor: 14,
            data: b"tail".to_vec(),
            truncated: true,
            eof: false,
        },
        TerminalReadChunk {
            cursor: 14,
            data: vec![],
            truncated: false,
            eof: true,
        },
    ]));
    let (send, receive) = async_channel::bounded(2);
    let stop = CancellationToken::new();
    let task = tokio::spawn(output::read(
        backend.clone(),
        scripted::session(),
        send,
        stop,
    ));
    let Event::Output(chunk, ack) = receive.recv().await.unwrap() else {
        panic!("output");
    };
    assert!(chunk.truncated);
    assert_eq!(*backend.reads.lock().unwrap(), vec![0]);
    tokio::task::yield_now().await;
    assert_eq!(backend.reads.lock().unwrap().len(), 1);
    ack.send(Ok(())).await.unwrap();
    let Event::Output(chunk, ack) = receive.recv().await.unwrap() else {
        panic!("EOF");
    };
    assert!(chunk.eof);
    assert_eq!(*backend.reads.lock().unwrap(), vec![0, 14]);
    ack.send(Ok(())).await.unwrap();
    assert!(task.await.unwrap().is_ok());
}
#[tokio::test]
async fn output_rejects_noncontiguous_cursors_and_cancels_while_parser_is_pending() {
    let broken = Arc::new(scripted::Scripted::new(vec![TerminalReadChunk {
        cursor: 9,
        data: b"x".to_vec(),
        truncated: false,
        eof: false,
    }]));
    let (send, _) = async_channel::bounded(2);
    assert!(
        output::read(broken, scripted::session(), send, CancellationToken::new())
            .await
            .is_err()
    );
    let backend = Arc::new(scripted::Scripted::new(vec![TerminalReadChunk {
        cursor: 1,
        data: b"x".to_vec(),
        truncated: false,
        eof: false,
    }]));
    let (send, recv) = async_channel::bounded(2);
    let stop = CancellationToken::new();
    let task = tokio::spawn(output::read(
        backend.clone(),
        scripted::session(),
        send,
        stop.clone(),
    ));
    let pending = recv.recv().await.unwrap();
    stop.cancel();
    assert!(tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap()
        .is_ok());
    assert_eq!(backend.reads.lock().unwrap().len(), 1);
    drop(pending);
}

#[test]
fn real_ssh_actor_locks_fences_takeover_resizes_and_closes_original_backend() {
    let services = crate::backend::Services::open().unwrap();
    let host = services.ext.terminals().unwrap();
    let server = services
        .async_runtime
        .block_on(crate::test_support::ssh_terminal::Server::start());
    let dir = tempfile::tempdir().unwrap();
    let dto = server.seed(&services, dir.path());
    services.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(20), async {
            let base = services.ext.ssh().connect(&dto.id).await.unwrap();
            let (client, rx) = host.start(
                &services.async_runtime,
                dto.id.clone(),
                base.connection_generation.unwrap(),
                80,
                24,
            );
            let Event::Started(session) = rx.recv().await.unwrap() else {
                panic!("expected start");
            };
            wait_state(&rx, State::Running).await;
            client.write(b"typed".to_vec()).unwrap();
            client.command(Command::Resize(105, 32)).unwrap();
            client
                .command(Command::Lock("fixture-lock".into()))
                .unwrap();
            wait_state(&rx, State::Locked).await;
            let before = server.counts.received.lock().unwrap().len();
            client.write(b"blocked".to_vec()).unwrap();
            wait_state(&rx, State::Locked).await;
            assert_eq!(before, server.counts.received.lock().unwrap().len());
            client
                .command(Command::Unlock("fixture-lock".into()))
                .unwrap();
            wait_state(&rx, State::Running).await;
            client.command(Command::Resize(106, 33)).unwrap();
            let stolen = host
                .backend
                .takeover(&session, TerminalInputHolder::RemoteViewer)
                .await
                .unwrap();
            client.write(b"stale".to_vec()).unwrap();
            wait_state(&rx, State::ControlLost).await;
            client.command(Command::Takeover).unwrap();
            wait_state(&rx, State::Running).await;
            assert!(host
                .backend
                .write(&session, &stolen, b"old owner")
                .await
                .is_err());
            client.write("中文".as_bytes().to_vec()).unwrap();
            let start = tokio::time::Instant::now();
            while !server.counts.sizes.lock().unwrap().contains(&(106, 33)) {
                assert!(start.elapsed() < Duration::from_secs(3));
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            drop(client);
            loop {
                match rx.recv().await.unwrap() {
                    Event::State(State::Closed, _) => break,
                    Event::Output(_, ack) => {
                        let _ = ack.send(Ok(())).await;
                    }
                    _ => {}
                }
            }
            assert!(
                !host
                    .backend
                    .recovery_status(&session)
                    .await
                    .unwrap()
                    .available
            );
            assert_eq!(server.counts.shells.load(Ordering::SeqCst), 1);
            assert!(
                !String::from_utf8_lossy(&server.counts.received.lock().unwrap()).contains("stale")
            );
            services.ext.ssh().disconnect(&dto.id).await.unwrap();
        })
        .await
        .unwrap();
    });
}
async fn wait_state(rx: &Receiver<Event>, expected: State) {
    loop {
        match rx.recv().await.unwrap() {
            Event::State(state, _) if state == expected => break,
            Event::Output(_, ack) => {
                let _ = ack.send(Ok(())).await;
            }
            _ => {}
        }
    }
}

#[test]
fn opening_refusal_generation_fence_and_cancelled_late_open_cleanup() {
    let services = crate::backend::Services::open().unwrap();
    let host = services.ext.terminals().unwrap();
    let server = services
        .async_runtime
        .block_on(crate::test_support::ssh_terminal::Server::start());
    let dir = tempfile::tempdir().unwrap();
    let dto = server.seed(&services, dir.path());
    services.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            let base = services.ext.ssh().connect(&dto.id).await.unwrap();
            let generation = base.connection_generation.unwrap();
            let (stale, events) = host.start(
                &services.async_runtime,
                dto.id.clone(),
                generation + 1,
                80,
                24,
            );
            wait_state(&events, State::Failed).await;
            drop(stale);
            assert_eq!(server.counts.shells.load(Ordering::Acquire), 0);
            server.counts.reject_shell.store(true, Ordering::Release);
            let (rejected, events) =
                host.start(&services.async_runtime, dto.id.clone(), generation, 80, 24);
            wait_state(&events, State::Failed).await;
            drop(rejected);
            server.counts.reject_shell.store(false, Ordering::Release);
            server.counts.delay_shell.store(true, Ordering::Release);
            let (pending, _events) =
                host.start(&services.async_runtime, dto.id.clone(), generation, 80, 24);
            while server.counts.shells.load(Ordering::Acquire) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            drop(pending);
            host.shutdown().await;
            let start = tokio::time::Instant::now();
            while server.counts.closed.load(Ordering::Acquire) < 2 {
                assert!(start.elapsed() < Duration::from_secs(2));
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            services.ext.ssh().disconnect(&dto.id).await.unwrap();
        })
        .await
        .unwrap();
    });
}
