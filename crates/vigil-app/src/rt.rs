//! A small Tokio runtime owned by the services, so blocking work and network
//! lookups run the same way whatever the front end (Tauri brings its own
//! runtime, the native app has none).

use std::sync::OnceLock;

use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

pub fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("vigil-rt")
            .enable_all()
            .build()
            .expect("failed to start the services runtime")
    })
}

/// Runs blocking work off the caller's thread; the handle can be awaited from any runtime.
pub fn spawn_blocking<F, R>(f: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    runtime().spawn_blocking(f)
}

/// Runs a future to completion on the services runtime (for callers that are not async).
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    runtime().block_on(f)
}
