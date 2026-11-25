//! Native regression probe for concurrent cloning/dropping of runtime handles.
//! Runs without application services, user data, windows, or a frontend server.
//! Run in a child process: an affected runtime may corrupt its heap and abort.

#[cfg(windows)]
fn stress<R: tauri::Runtime>() {
    use std::sync::{Arc, Barrier};

    const WORKERS: usize = 8;
    const ITERATIONS: usize = 500_000;
    let mut runtime = R::new(Default::default()).expect("create native runtime");
    let shared = Arc::new(runtime.handle());
    let barrier = Arc::new(Barrier::new(WORKERS + 1));

    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            let shared = Arc::clone(&shared);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                barrier.wait();
                for _ in 0..ITERATIONS {
                    drop(std::hint::black_box(shared.as_ref().clone()));
                }
            });
        }
        barrier.wait();
        for _ in 0..ITERATIONS {
            drop(std::hint::black_box(shared.as_ref().clone()));
        }
    });

    // Also exercise teardown of the event handler after the concurrent work.
    #[allow(deprecated)]
    runtime.run_iteration(|_| {});
    let late_handle = runtime.handle();
    drop(shared);
    drop(runtime);
    // Real async work can retain a handle after the UI event loop is gone.
    // Its last drop must not destroy the Tao target on a worker thread.
    std::thread::spawn(move || drop(late_handle))
        .join()
        .expect("drop expired handle on worker");
    println!(
        "PASS: {} handle clones, native teardown and late worker drop",
        (WORKERS + 1) * ITERATIONS
    );
}

fn main() {
    #[cfg(windows)]
    stress::<tauri::Wry>();
    #[cfg(not(windows))]
    eprintln!("This regression probe targets the Windows event loop.");
}
