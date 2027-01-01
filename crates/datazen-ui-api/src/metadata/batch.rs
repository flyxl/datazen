//! Metadata batch coalescing, isolated per identity/config/target.
//!
//! Ported from React `packages/frontend/src/lib/metadata/batch.ts` (tasklist
//! T031). The P4 contract is the one [`identity`](super::identity) derives
//! keys for: metadata *batches* (e.g. "load columns for these tables") must
//! never mix requests that belong to different connections, config revisions,
//! or targets — a batch keyed without the target can silently merge two
//! targets' results. [`MetadataBatcher`] groups queued keys by their full
//! [`metadata_batch_bucket`] bucket (identity + config + target *namespace*),
//! so each bucket gets its own in-flight batch, while identical keys inside
//! one bucket deduplicate by their spelling (the caller enqueues cache keys
//! and the batcher only dedups the strings — the key derivations stay
//! single-sourced in `identity.rs`).
//!
//! ## Timer semantics: `setTimeout` → deadline + host-driven flush
//!
//! React arms a real `setTimeout` per bucket and lets the browser event loop
//! fire it. A Rune frame loop has no such side channel — the repo precedent
//! (CopyableError's 1500 ms "copied" transient in
//! `crates/datazen-ui/src/ui/copyable.rs`) is that **the library computes and
//! holds the deadline, the host supplies `now` when judging, and the host
//! schedules the wake** (`Tx::wake_after`, woken against
//! `Frame::wake_deadline`). This port follows that discipline exactly:
//!
//! - each pending bucket holds an absolute `due_at`: the clock reading at
//!   which its trailing debounce expires (`enqueue` time + `debounce_ms`,
//!   re-anchored on every enqueue);
//! - [`enqueue`](MetadataBatcher::enqueue) reads the deadline anchor from the
//!   injected [`MetadataBatcherOptions::now`] clock;
//! - the host judges expiry each frame with
//!   [`flush_due`](MetadataBatcher::flush_due) and schedules its wake from
//!   [`next_due`](MetadataBatcher::next_due), e.g.
//!   `tx.wake_after(Duration::from_millis(next_due - now))`.
//!
//! React declares `now?: () => number` but its implementation never reads it
//! (the timer is a real `setTimeout`); the port finally puts that injection
//! to work as the anchor clock. One deviation from React-as-written, forced
//! by the immediate-mode model and documented here: with `debounce_ms > 0`
//! but **no injected clock**, `enqueue` arms no deadline — without a clock
//! there is no meaningful "later", so flushing is fully manual
//! (`flush_now`), the same posture as React's default `debounceMs: 0`. The
//! clock unit is milliseconds by convention (React's `debounceMs` and the
//! production consumer's `DEFAULT_BATCH_DEBOUNCE_MS = 40` are ms); hosts
//! whose frame clock reads seconds (`Tx::clock()` is an `f64` seconds value)
//! convert before enqueue.
//!
//! ## What the sync port drops
//!
//! React's [`BatchFlush`] may return `Promise<void>` and `flushNow` awaits
//! each bucket sequentially. This module is pure and synchronous (the api
//! crate compiles for wasm32 and the UI event loop is sync); a sync callback
//! preserves React's callback *order* exactly, and the async half is owned
//! by the production consumer's port — `stores/schemaColumnBatcher.ts`,
//! tasklist T405 — which bridges through the adapter's blocking poll.
//!
//! ## Ordering semantics carried over from JavaScript
//!
//! React's `pending` is a `Map`, so `flushNow()` (all) and `invalidate()`
//! walk buckets in **insertion order**, and `flushNow` snapshots the bucket
//! list *before* flushing — buckets enqueued mid-pass are left for the next
//! flush. `Vec<PendingBatch>` reproduces both properties (and keeps the
//! bucket lookup a linear scan, honest at these sizes). React's
//! `Set<string>` keys keep the **first** insertion position on re-add;
//! a membership-checked `Vec` reproduces that, so a flush payload lists keys
//! in first-seen order. React's `flushBucket` also removes the entry before
//! the flush callback runs, so a callback that re-enqueues its own bucket
//! starts a fresh batch — mirrored by removal-before-callback here (in the
//! sync port the callback cannot re-enter the batcher at all, which is a
//! strictly stronger guarantee).
//!
//! batch.ts's tail `export { metadataCacheKey }` has no module-level
//! counterpart here: the Rust re-export chain (`metadata::mod.rs` →
//! `lib.rs`, i.e. `crate::metadata::metadata_cache_key` /
//! `crate::metadata_cache_key`) already covers that contract, and a test
//! below pins both paths.

use super::identity::{metadata_batch_bucket, MetadataIdentityInput};

/// React `BatchFlush = (bucket: string, keys: string[]) => void | Promise<void>`.
///
/// The sync half: the callback owns the batch's side effect (the metadata
/// read). `keys` is the batch's deduplicated key list in first-seen order,
/// handed over owned, like React's fresh `[...batch.keys]` array. The
/// `Promise` half is deliberately out of scope — see the module docs.
pub type BatchFlush = Box<dyn FnMut(&str, Vec<String>)>;

/// React's `now?: () => number` — the injectable clock that anchors debounce
/// deadlines. Reads milliseconds (the unit `debounce_ms` is expressed in).
/// Hosts wire it to their frame clock — typically a shared `Rc<Cell<u64>>`
/// the frame loop refreshes from `tx.clock()` (a closure cannot capture the
/// per-frame `Tx` itself); tests wire it to a counter cell for deterministic
/// drives.
pub type MetadataClock = Box<dyn Fn() -> u64>;

/// React `MetadataBatcherOptions` (`debounceMs?`, `now?`).
#[derive(Default)]
pub struct MetadataBatcherOptions {
    /// Trailing coalescing window, in milliseconds of the clock unit. `0`
    /// (React's default) arms no deadline: nothing auto-flushes, and only
    /// [`flush_now`](MetadataBatcher::flush_now) / `invalidate` move buckets.
    pub debounce_ms: u64,
    /// Deadline anchor clock. Required to arm timers — see the module docs
    /// for the no-clock rule.
    pub now: Option<MetadataClock>,
}

/// One queued batch: its bucket key, its deduplicated key set, and the port
/// of React's `timer: setTimeout | null` — the absolute clock reading at
/// which the trailing debounce expires (`None` = no timer armed).
struct PendingBatch {
    /// The bucket this batch is isolated to (identity + config + target
    /// namespace); also the key the entry is filed under.
    bucket: String,
    /// Deduplicated enqueued cache keys, first-seen order (React's `Set`).
    keys: Vec<String>,
    /// `timer` port: deadline in clock milliseconds, `None` when unarmed.
    due_at: Option<u64>,
}

/// Collects per-bucket metadata requests and flushes them as deduped batches.
///
/// Construct with [`new`](Self::new) (React's `options = {}` default) or
/// [`with_options`](Self::with_options). Every method mirrors its React
/// counterpart one-for-one; the timer-drive additions are
/// [`flush_due`](Self::flush_due) and [`next_due`](Self::next_due).
pub struct MetadataBatcher {
    flush: BatchFlush,
    debounce_ms: u64,
    now: Option<MetadataClock>,
    /// React's `pending: Map<string, PendingBatch>` — a `Map` walks in
    /// insertion order, so the entry list does too.
    pending: Vec<PendingBatch>,
}

impl MetadataBatcher {
    /// `new MetadataBatcher(flush)` — React's default options
    /// (`debounceMs: 0`, no clock, fully manual flushing).
    pub fn new(flush: BatchFlush) -> Self {
        Self::with_options(flush, MetadataBatcherOptions::default())
    }

    /// `new MetadataBatcher(flush, options)`.
    pub fn with_options(flush: BatchFlush, options: MetadataBatcherOptions) -> Self {
        Self {
            flush,
            debounce_ms: options.debounce_ms,
            now: options.now,
            pending: Vec::new(),
        }
    }

    /// Queue one metadata key for its identity/config/target bucket.
    ///
    /// React's `enqueue(input, key)`: buckets through
    /// [`metadata_batch_bucket`], dedups `key` inside the bucket (first-seen
    /// position kept), and re-arms the trailing debounce — every enqueue
    /// moves the bucket's deadline to `clock() + debounce_ms`, so a burst
    /// keeps deferring until the bucket has been quiet for the window.
    pub fn enqueue(&mut self, input: &MetadataIdentityInput, key: impl Into<String>) {
        let bucket = metadata_batch_bucket(input);
        let key = key.into();
        // React clears the old timer, then arms a new one only when
        // `debounceMs > 0`. The no-clock rule (module docs) folds into the
        // same condition: no clock, no anchor, no deadline.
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

    /// Flush one bucket immediately, or all when `bucket` is `None`.
    ///
    /// React's `flushNow(bucket?)`: with a bucket, an unknown name is a
    /// no-op; without one, every pending bucket flushes in insertion order.
    /// Returns the number of buckets flushed (additive observability; React
    /// resolves `Promise<void>`).
    pub fn flush_now(&mut self, bucket: Option<&str>) -> usize {
        match bucket {
            Some(bucket) => self.flush_bucket(bucket),
            // React snapshots `[...this.pending.keys()]` before flushing, so
            // buckets enqueued mid-pass wait for the next flush. The cloned
            // list is that snapshot.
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

    /// Drop pending requests for every bucket matching the invalidation rule.
    ///
    /// React's `invalidate(matches)`: matching entries are removed together
    /// with their armed deadline — an invalidated bucket never fires later,
    /// which is React's `clearTimeout` on the same line as the delete.
    pub fn invalidate(&mut self, mut matches: impl FnMut(&str) -> bool) {
        // React walks a snapshot of entries and deletes matches; `retain`
        // with the negated predicate is that walk (the predicate cannot
        // re-enter the batcher from inside a sync call).
        self.pending.retain(|batch| !matches(&batch.bucket));
    }

    /// Number of pending **buckets** (observability / tests) — React's `size`
    /// is the `Map`'s entry count, not the key count.
    pub fn size(&self) -> usize {
        self.pending.len()
    }

    /// Earliest armed deadline across all buckets, in clock milliseconds.
    ///
    /// Additive (React had no analogue — its event loop owned the timer):
    /// the host schedules its wake from this, e.g.
    /// `tx.wake_after(Duration::from_millis(next_due - now))`, the same
    /// discipline CopyableError's copied transient uses. `None` when no
    /// bucket has an armed deadline.
    pub fn next_due(&self) -> Option<u64> {
        self.pending.iter().filter_map(|batch| batch.due_at).min()
    }

    /// Flush every bucket whose deadline has passed `now`.
    ///
    /// The timer-drive half of the `setTimeout` port (module docs): the host
    /// calls this each frame with its clock reading; buckets with
    /// `due_at <= now` flush in insertion order. Returns how many flushed.
    /// Unarmed buckets (`debounce_ms == 0`, or no clock) are never due —
    /// only [`flush_now`](Self::flush_now) moves them.
    pub fn flush_due(&mut self, now: u64) -> usize {
        let due: Vec<String> = self
            .pending
            .iter()
            .filter(|batch| batch.due_at.is_some_and(|due| due <= now))
            .map(|batch| batch.bucket.clone())
            .collect();
        due.iter().map(|bucket| self.flush_bucket(bucket)).sum()
    }

    /// React's private `flushBucket(bucket)`: a missing bucket is a no-op;
    /// the entry (and its deadline) is removed *before* the flush callback
    /// runs, so a callback that re-enqueues this bucket starts a fresh batch
    /// instead of mutating the one being flushed.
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
