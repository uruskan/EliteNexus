//! Tiny background-job helper: run a closure on a worker thread, poll the result each frame.
//! Keeps the UI thread free of database queries and network calls.

use crossbeam_channel::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub struct Job<T> {
    rx: Receiver<T>,
    started: Instant,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        Job { rx, started: Instant::now() }
    }

    /// The result once finished; afterwards the job is spent (keep the value yourself).
    pub fn poll(&mut self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }

    /// Like [`Self::poll`], but a job that ended without a result (its thread or task panicked; crash.log has it) gives
    /// `lost()`, so whoever waits for it stops waiting and can say so, rather than waiting for the rest of the run.
    pub fn poll_or(&mut self, lost: impl FnOnce() -> T) -> Option<T> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Disconnected) => {
                tracing::warn!("a background job ended without a result");
                Some(lost())
            }
            Err(TryRecvError::Empty) => None,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}

impl<T: Send + 'static> Job<T> {
    /// Runs a future on the shared tokio runtime (network calls).
    pub fn spawn_async<F>(ctx: &egui::Context, rt: &tokio::runtime::Handle, fut: F) -> Self
    where
        F: std::future::Future<Output = T> + Send + 'static,
    {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        rt.spawn(async move {
            let _ = tx.send(fut.await);
            ctx.request_repaint();
        });
        Job { rx, started: Instant::now() }
    }
}

/// A job slot plus its last result and how long it took.
pub struct Slot<T> {
    pub job: Option<Job<T>>,
    pub last: Option<T>,
    pub took: Option<Duration>,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot { job: None, last: None, took: None }
    }
}

impl<T> Slot<T> {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

impl<T: Send + 'static> Slot<T> {
    pub fn run(&mut self, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
        self.job = Some(Job::spawn(ctx, f));
    }

    pub fn run_async<F>(&mut self, ctx: &egui::Context, rt: &tokio::runtime::Handle, fut: F)
    where
        F: std::future::Future<Output = T> + Send + 'static,
    {
        self.job = Some(Job::spawn_async(ctx, rt, fut));
    }

    /// Call every frame; returns true when a new result just arrived. A job that ended without one (its thread or task
    /// panicked; crash.log has it) is let go: the slot is no longer busy, keeps the result it had, and can run again,
    /// rather than showing its spinner for the rest of the run.
    pub fn tick(&mut self) -> bool {
        let Some(job) = self.job.as_mut() else { return false };
        match job.rx.try_recv() {
            Ok(v) => {
                self.took = Some(job.elapsed());
                self.last = Some(v);
                self.job = None;
                true
            }
            Err(TryRecvError::Disconnected) => {
                tracing::warn!("a background job ended without a result");
                self.took = Some(job.elapsed());
                self.job = None;
                false
            }
            Err(TryRecvError::Empty) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A job whose thread panics stops being busy: before, the slot waited for it for the rest of the run, its spinner
    /// drawing every frame and the search never running again.
    #[test]
    fn a_job_that_panics_stops_being_busy() {
        let mut slot: Slot<Result<u32, String>> = Slot { last: Some(Ok(1)), ..Slot::default() };
        slot.run(&egui::Context::default(), || -> Result<u32, String> { std::panic::resume_unwind(Box::new("boom")) });
        let start = Instant::now();
        while slot.busy() && start.elapsed() < Duration::from_secs(5) {
            assert!(!slot.tick());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!slot.busy());
        assert_eq!(slot.last, Some(Ok(1)));
        // And it runs again.
        slot.run(&egui::Context::default(), || Ok(2));
        while !slot.tick() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(slot.last, Some(Ok(2)));
    }

    /// The jobs polled directly (the update's download and check, a folder picker, the faction overview, the market
    /// database's figures) waited for good when their worker panicked: `poll_or` answers for it.
    #[test]
    fn poll_or_answers_for_a_job_that_panicked() {
        let ctx = egui::Context::default();
        let mut job: Job<Result<u32, String>> = Job::spawn(&ctx, || -> Result<u32, String> { std::panic::resume_unwind(Box::new("boom")) });
        let start = Instant::now();
        let got = loop {
            if let Some(r) = job.poll_or(|| Err("lost".into())) {
                break r;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "still waiting");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(got, Err("lost".to_string()));
        // A job that finishes gives its own result.
        let mut job = Job::spawn(&ctx, || Ok::<u32, String>(7));
        let got = loop {
            if let Some(r) = job.poll_or(|| Err("lost".into())) {
                break r;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "still waiting");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(got, Ok(7));
    }
}
