//! Ephemeral exact-execution negative evidence; never part of policy or output.
use super::rc::ExecutionId;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CAP: usize = 128;
const TTL: Duration = Duration::from_secs(120);
const MAX_ID_BYTES: usize = 256;

#[derive(Default)]
pub(super) struct Receipts(Mutex<Vec<(ExecutionId, Instant)>>);

impl Receipts {
    pub(super) fn record(&self, id: &ExecutionId) {
        self.record_at(id, Instant::now());
    }

    fn record_at(&self, id: &ExecutionId, now: Instant) {
        // This is never a reason to alter the underlying execution result.
        if id.as_str().is_empty() || id.as_str().len() > MAX_ID_BYTES {
            return;
        }
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        entries.retain(|(_, seen)| now.saturating_duration_since(*seen) < TTL);
        if entries.len() < CAP && !entries.iter().any(|(seen, _)| seen == id) {
            entries.push((id.clone(), now));
        }
    }

    pub(super) fn take_once(&self, id: &ExecutionId) -> bool {
        self.take_at(id, Instant::now())
    }

    fn take_at(&self, id: &ExecutionId, now: Instant) -> bool {
        let Ok(mut entries) = self.0.lock() else {
            return false;
        };
        entries.retain(|(_, seen)| now.saturating_duration_since(*seen) < TTL);
        let Some(index) = entries.iter().position(|(seen, _)| seen == id) else {
            return false;
        };
        entries.swap_remove(index);
        true
    }

    pub(super) fn forget(&self, id: &ExecutionId) {
        if let Ok(mut entries) = self.0.lock() {
            entries.retain(|(seen, _)| seen != id);
        }
    }
}

#[cfg(test)]
mod tests;
