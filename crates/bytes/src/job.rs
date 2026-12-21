//! Work on a thread of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

use crate::Wake;

/// Work that is going on in the background. Dropping it stops the work.
pub struct Job<T> {
    results: Receiver<T>,
    stop: Arc<AtomicBool>,
    read: Arc<AtomicU64>,
    done: bool,
}

impl<T: Send + 'static> Job<T> {
    /// Runs `work` on a new thread. Its results are picked up with [`Job::take`].
    pub(crate) fn start(wake: Wake, work: impl FnOnce(&Worker<T>) + Send + 'static) -> Job<T> {
        let (results, inbox) = channel();
        let (stop, read) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let worker = Worker { results, stop: stop.clone(), read: read.clone(), wake: wake.clone() };
        let run = move || {
            work(&worker);
            drop(worker);
            wake();
        };
        // A web page has one thread: the work is done before the job is handed out.
        #[cfg(target_family = "wasm")]
        run();
        // Without a thread nothing is sent, and the job counts as done.
        #[cfg(not(target_family = "wasm"))]
        let _ = std::thread::Builder::new().name("bytes".into()).spawn(run);
        Job { results: inbox, stop, read, done: false }
    }

    /// The next result, if there is one already.
    pub fn take(&mut self) -> Option<T> {
        match self.results.try_recv() {
            Ok(one) => Some(one),
            Err(e) => {
                self.done |= e == TryRecvError::Disconnected;
                None
            }
        }
    }

    /// The next result, waiting for it no longer than `time`.
    pub fn wait(&mut self, time: Duration) -> Option<T> {
        match self.results.recv_timeout(time) {
            Ok(one) => Some(one),
            Err(e) => {
                self.done |= e == RecvTimeoutError::Disconnected;
                None
            }
        }
    }

    /// Whether the work is over and every result was picked up.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// How many bytes were gone through so far.
    pub fn bytes_read(&self) -> u64 {
        self.read.load(Ordering::Relaxed)
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The side of a [`Job`] that works.
pub(crate) struct Worker<T> {
    results: Sender<T>,
    stop: Arc<AtomicBool>,
    read: Arc<AtomicU64>,
    wake: Wake,
}

impl<T> Worker<T> {
    /// Hands over a result and says so. False when nobody wants it any more.
    pub fn send(&self, result: T) -> bool {
        let sent = self.results.send(result).is_ok();
        (self.wake)();
        sent && !self.stopped()
    }

    /// Whether the job was dropped.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Counts `bytes` more as gone through.
    pub fn went_on(&self, bytes: u64) {
        self.read.fetch_add(bytes, Ordering::Relaxed);
    }
}
