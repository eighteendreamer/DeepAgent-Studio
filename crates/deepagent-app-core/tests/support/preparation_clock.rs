//! Keep real fixture preparation separate from a paused lifecycle clock.
//!
//! A blocking task inhibits Tokio's auto-advance without spinning on the test
//! executor while the database, SDK or child process is getting ready.

use std::sync::mpsc;
use std::time::Duration;

pub struct PreparationClock {
    release: mpsc::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

pub fn hold_preparation_clock(boundary: &'static str) -> PreparationClock {
    let (release, receiver) = mpsc::channel();
    let task = tokio::task::spawn_blocking(move || {
        // This wall-clock bound only catches a stuck fixture. Dropping the
        // sender on panic also releases the worker during runtime shutdown.
        if let Err(mpsc::RecvTimeoutError::Timeout) = receiver.recv_timeout(Duration::from_secs(60))
        {
            panic!("fixture did not reach {boundary} within preparation watchdog");
        }
    });
    PreparationClock { release, task }
}

pub async fn release_preparation_clock(clock: PreparationClock) {
    drop(clock.release);
    clock.task.await.expect("preparation watchdog failed");
}

#[tokio::test(start_paused = true)]
async fn preparation_stops_auto_advance_only_until_release() {
    let clock = hold_preparation_clock("fixture ready");
    let start = tokio::time::Instant::now();
    let (ready, wait) = tokio::sync::oneshot::channel();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        let _ = ready.send(());
    });
    tokio::time::timeout(Duration::from_secs(1), wait)
        .await
        .unwrap()
        .unwrap();
    worker.join().unwrap();
    assert_eq!(start.elapsed(), Duration::ZERO);
    release_preparation_clock(clock).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(start.elapsed() >= Duration::from_secs(1));
}
