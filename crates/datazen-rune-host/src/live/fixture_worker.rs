use super::HostJob;
use std::thread::JoinHandle;
use tokio::sync::mpsc::{UnboundedSender, WeakUnboundedSender};

pub(super) struct Guard {
    thread: Option<JoinHandle<()>>,
    jobs: WeakUnboundedSender<HostJob>,
}

impl Guard {
    pub(super) fn new(thread: JoinHandle<()>, jobs: &UnboundedSender<HostJob>) -> Self {
        Self {
            thread: Some(thread),
            jobs: jobs.downgrade(),
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.jobs.strong_count() != 0 {
            return;
        }
        let Some(thread) = self.thread.take() else {
            return;
        };
        if let Err(panic) = thread.join() {
            if !std::thread::panicking() {
                std::panic::resume_unwind(panic);
            }
        }
    }
}
