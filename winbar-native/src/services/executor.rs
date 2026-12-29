//! Bounded background worker pool eliminating per-action OS thread spawn storms.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Fixed-size worker pool backed by a bounded queue (`TrySendError::Full` drops safely
/// instead of allocating unbounded threads or memory).
pub struct BoundedExecutor {
    tx: Option<SyncSender<Job>>,
    workers: Vec<JoinHandle<()>>,
}

impl BoundedExecutor {
    /// Spawns `thread_count` reusable worker threads sharing a `queue_cap`-slot queue.
    pub fn new(name_prefix: &str, thread_count: usize, queue_cap: usize) -> Self {
        let count = thread_count.max(1);
        let cap = queue_cap.max(4);
        let (tx, rx) = mpsc::sync_channel::<Job>(cap);
        let shared_rx: Arc<Mutex<Receiver<Job>>> = Arc::new(Mutex::new(rx));
        let mut workers = Vec::with_capacity(count);
        for idx in 0..count {
            let rx_clone = Arc::clone(&shared_rx);
            let name = format!("{name_prefix}-{idx}");
            match thread::Builder::new().name(name).spawn(move || {
                loop {
                    let job = {
                        let guard = rx_clone.lock().unwrap_or_else(|p| p.into_inner());
                        guard.recv()
                    };
                    match job {
                        Ok(run) => run(),
                        Err(_) => break,
                    }
                }
            }) {
                Ok(h) => workers.push(h),
                Err(err) => tracing::error!(error = %err, "Failed to spawn pool worker"),
            }
        }
        Self {
            tx: Some(tx),
            workers,
        }
    }

    /// Submits a job without blocking the UI thread; returns `false` if queue is full or closed.
    pub fn spawn<F>(&self, job: F) -> bool
    where
        F: FnOnce() + Send + 'static,
    {
        match &self.tx {
            Some(tx) => tx.try_send(Box::new(job)).is_ok(),
            None => false,
        }
    }

    /// Stops accepting new jobs and joins all pool workers.
    pub fn shutdown(&mut self) {
        self.tx.take();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for BoundedExecutor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn executes_jobs_and_joins_cleanly() {
        let mut pool = BoundedExecutor::new("test-pool", 2, 16);
        let hits = Arc::new(AtomicUsize::new(0));
        for _ in 0..8 {
            let h = Arc::clone(&hits);
            assert!(pool.spawn(move || {
                h.fetch_add(1, Ordering::Relaxed);
            }));
        }
        pool.shutdown();
        assert_eq!(hits.load(Ordering::Relaxed), 8);
        assert!(!pool.spawn(|| {}));
    }
}
