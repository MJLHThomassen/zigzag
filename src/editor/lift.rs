//! The fills under what's being dragged, whole again while it's off them
//! (see [`Lift`]), worked out off the UI thread: with a lot of lettering
//! over them that takes seconds on a slow tablet, and the drag would only
//! begin after it.
//!
//! As with a plan (see [`super::planner`]), one that's quick is waited for,
//! so it's there in the frame the drag starts; a slow one shows when it's
//! done, the object following the pointer meanwhile.

use super::planner::{LatestJob, Wake};
use crate::design::{Lift, Lifted};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};

#[derive(Default)]
pub struct Lifter {
    jobs: Option<SyncSender<()>>,
    latest: Arc<LatestJob<Lift>>,
    done: Option<Receiver<(u64, Option<Lifted>)>>,
    /// The number of the newest one asked for.
    newest: u64,
}

impl Lifter {
    fn start(&mut self, wake: Wake) {
        let (job_tx, job_rx) = mpsc::sync_channel::<()>(1);
        let (done_tx, done_rx) = mpsc::channel();
        let latest = self.latest.clone();
        std::thread::Builder::new()
            .name("drag-lift".into())
            .spawn(move || {
                while job_rx.recv().is_ok() {
                    let Some((n, lift)) = latest.take() else { continue };
                    // (An internal error: the drag goes on without them.)
                    let lifted = crate::design::caught(|| lift.work()).unwrap_or_default();
                    if done_tx.send((n, lifted)).is_err() {
                        return;
                    }
                    wake();
                }
            })
            .ok();
        self.jobs = Some(job_tx);
        self.done = Some(done_rx);
    }

    /// Have `lift` worked out, `wake` called when it is: the number it's
    /// taken in by. None when there's no worker to do it.
    pub fn send(&mut self, lift: Lift, wake: Wake) -> Option<u64> {
        if self.jobs.is_none() {
            self.start(wake);
        }
        self.newest += 1;
        let sent = self.jobs.as_ref().is_some_and(|tx| self.latest.send(tx, self.newest, lift));
        if !sent {
            self.jobs = None;
        }
        sent.then_some(self.newest)
    }

    /// Number `n`, if it's done, waiting no longer than `ms` for it. (None
    /// inside: there's nothing to show for it.)
    pub fn take(&mut self, n: u64, ms: f64) -> Option<Option<Lifted>> {
        let start = std::time::Instant::now();
        let most = std::time::Duration::from_secs_f64(ms / 1000.0);
        loop {
            // (Those of drags that are over are dropped.)
            match self.done.as_ref()?.recv_timeout(most.saturating_sub(start.elapsed())) {
                Ok((m, lifted)) if m == n => return Some(lifted),
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    (self.jobs, self.done) = (None, None);
                    return Some(None);
                }
            }
        }
    }
}
