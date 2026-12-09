//! Keep real fixture preparation separate from a paused lifecycle clock.
//!
//! Database migrations and SDK setup use wall time. Until the selected boundary
//! is reached, a runnable task prevents Tokio from auto-advancing virtual time.
//! Callers abort the task at that boundary, then drive cancellation or timeout.

pub fn hold_preparation_clock(boundary: &'static str) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let started = std::time::Instant::now();
        while started.elapsed() < std::time::Duration::from_secs(10) {
            tokio::task::yield_now().await;
        }
        // Stop keeping the clock runnable even when a fixture is broken.
        panic!("fixture did not reach {boundary} within preparation watchdog");
    })
}

pub async fn release_preparation_clock(task: tokio::task::JoinHandle<()>) {
    task.abort();
    let error = task
        .await
        .expect_err("preparation hold must run until released");
    assert!(error.is_cancelled(), "preparation watchdog failed: {error}");
}
