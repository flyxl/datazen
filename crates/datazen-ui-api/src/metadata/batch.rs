
use super::identity::{metadata_batch_bucket, MetadataIdentityInput};

pub type BatchFlush = Box<dyn FnMut(&str, Vec<String>)>;

pub type MetadataClock = Box<dyn Fn() -> u64>;

#[derive(Default)]
pub struct MetadataBatcherOptions {
    pub debounce_ms: u64,
    pub now: Option<MetadataClock>,
}

struct PendingBatch {
    bucket: String,
    keys: Vec<String>,
    due_at: Option<u64>,
}

pub struct MetadataBatcher {
    flush: BatchFlush,
    debounce_ms: u64,
    now: Option<MetadataClock>,
    pending: Vec<PendingBatch>,
}

impl MetadataBatcher {
    pub fn new(flush: BatchFlush) -> Self {
        Self::with_options(flush, MetadataBatcherOptions::default())
    }

    pub fn with_options(flush: BatchFlush, options: MetadataBatcherOptions) -> Self {
        Self {
            flush,
            debounce_ms: options.debounce_ms,
            now: options.now,
            pending: Vec::new(),
        }
    }

    pub fn enqueue(&mut self, input: &MetadataIdentityInput, key: impl Into<String>) {
        let bucket = metadata_batch_bucket(input);
        let key = key.into();
        let due_at = if self.debounce_ms > 0 {
            self.now
                .as_ref()
                .map(|clock| clock().saturating_add(self.debounce_ms))
        } else {
            None
        };
        if let Some(batch) = self.pending.iter_mut().find(|batch| batch.bucket == bucket) {
            if !batch.keys.contains(&key) {
                batch.keys.push(key);
            }
            batch.due_at = due_at;
        } else {
            self.pending.push(PendingBatch {
                bucket,
                keys: vec![key],
                due_at,
            });
        }
    }

    pub fn flush_now(&mut self, bucket: Option<&str>) -> usize {
        match bucket {
            Some(bucket) => self.flush_bucket(bucket),
            None => {
                let buckets: Vec<String> = self
                    .pending
                    .iter()
                    .map(|batch| batch.bucket.clone())
                    .collect();
                buckets.iter().map(|bucket| self.flush_bucket(bucket)).sum()
            }
        }
    }

    pub fn invalidate(&mut self, mut matches: impl FnMut(&str) -> bool) {
        self.pending.retain(|batch| !matches(&batch.bucket));
    }

    pub fn size(&self) -> usize {
        self.pending.len()
    }

    pub fn next_due(&self) -> Option<u64> {
        self.pending.iter().filter_map(|batch| batch.due_at).min()
    }

    pub fn flush_due(&mut self, now: u64) -> usize {
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|batch| batch.due_at.is_some_and(|due| due <= now))
            .map(|batch| batch.bucket.clone())
            .collect();
        due.iter().map(|bucket| self.flush_bucket(bucket)).sum()
    }

    fn flush_bucket(&mut self, bucket: &str) -> usize {
        let Some(index) = self.pending.iter().position(|batch| batch.bucket == bucket) else {
            return 0;
        };
        let batch = self.pending.remove(index);
        (self.flush)(&batch.bucket, batch.keys);
        1
    }
}

#[cfg(test)]
mod tests;
