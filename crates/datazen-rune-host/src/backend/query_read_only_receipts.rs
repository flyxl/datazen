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
mod tests {
    use super::*;

    #[test]
    fn exact_one_shot_and_explicit_forget() {
        let store = Receipts::default();
        let another_backend = Receipts::default();
        let exact = ExecutionId::new("execution-A");
        let foreign = ExecutionId::new("execution-B");
        let now = Instant::now();
        store.record_at(&exact, now);
        store.record_at(&foreign, now);
        assert!(!another_backend.take_at(&exact, now));
        assert!(!store.take_at(&ExecutionId::new("execution-a"), now));
        assert!(store.take_at(&exact, now));
        assert!(!store.take_at(&exact, now));
        store.forget(&foreign);
        assert!(!store.take_at(&foreign, now));
    }

    #[test]
    fn duplicates_do_not_extend_ttl_and_expiry_is_inclusive() {
        let store = Receipts::default();
        let id = ExecutionId::new("one");
        let now = Instant::now();
        store.record_at(&id, now);
        store.record_at(&id, now + TTL / 2);
        assert!(!store.take_at(&id, now + TTL));
        store.record_at(&id, now + TTL);
        assert!(store.take_at(&id, now + TTL + TTL / 2));
    }

    #[test]
    fn cap_preserves_existing_facts_and_bad_ids_are_not_stored() {
        let store = Receipts::default();
        let now = Instant::now();
        let empty = ExecutionId::new("");
        let oversized = ExecutionId::new("x".repeat(MAX_ID_BYTES + 1));
        store.record_at(&empty, now);
        store.record_at(&oversized, now);
        for i in 0..CAP {
            store.record_at(&ExecutionId::new(format!("execution-{i}")), now);
        }
        let extra = ExecutionId::new("extra");
        store.record_at(&extra, now);
        assert!(!store.take_at(&empty, now));
        assert!(!store.take_at(&oversized, now));
        assert!(!store.take_at(&extra, now));
        assert!(store.take_at(&ExecutionId::new("execution-0"), now));
        store.record_at(&extra, now);
        assert!(store.take_at(&extra, now));
    }
}
