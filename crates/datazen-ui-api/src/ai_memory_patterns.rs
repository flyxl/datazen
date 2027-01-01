//! Automatic memory-pattern extraction — ported from React
//! `packages/frontend/src/lib/aiMemoryPatterns.ts` (tasklist T205,
//! 91 lines).
//!
//! The execution-complete seam that feeds the T179 correction hooks feeds
//! this one too: after a successful run the editor asks the host to mine
//! the recent query history for repeating SQL shapes (the T14 extractor's
//! candidate pass). The UI reads one page of successful statements — the
//! last 14 days, at most 100 rows, most recent first — and hands the
//! samples plus the SQL that just ran to
//! `aiCommands.memoryExtractCandidates`; the host owns the actual pattern
//! mining. Learning must never make the successful query look failed, so
//! a history read or IPC rejection is swallowed and never surfaces as a
//! query failure (the React doc comments' own contract).
//!
//! ## The seams (each names its owning migration task)
//!
//! | React import | Port seam | Owner |
//! | --- | --- | --- |
//! | `commands/query` (`queryCommands.getQueryHistoryPage`) | [`MemoryPatternCommands::get_query_history_page`] over the lean [`QueryHistoryPageParams`] / [`QueryHistoryPage`] / [`HistorySort`] mirrors | commands/query port task |
//! | `commands/ai` (`aiCommands.memoryExtractCandidates`) | [`MemoryPatternCommands::memory_extract_candidates`] — `Result` per the T040 await→`Result` precedent | commands/ai port task |
//! | `../types` (`AiMemorySqlSample`) | already ported (T042): [`AiMemorySqlSample`](crate::ai_types::AiMemorySqlSample) | done |
//! | `../types` (`QueryHistoryEntry`) | already ported: [`QueryHistoryEntry`](crate::connection_types::QueryHistoryEntry) | done |
//!
//! ## The promise loop → state machine (this port's one substitution)
//!
//! React keeps two module-level maps — `inFlight` (the running extraction
//! promise per connection/database) and `pending` (a single follow-up slot
//! per scope) — and a promise loop that reruns with the newest queued
//! input whenever a pass lands. The crate is sync, so the loop becomes an
//! explicit machine the host drives:
//! [`MemoryPatternScheduler::submit`] decides what runs now (a fresh pass,
//! a coalesced join behind the in-flight pass, or a guarded no-op), and
//! [`MemoryPatternScheduler::finish`] closes a completed pass — any
//! outcome — and hands back the one queued rerun. The desktop host drives
//! it step-wise (dispatch the pass to a worker, report `finish` on
//! completion), while [`extract_memory_patterns_if_needed`] is the
//! synchronous whole-loop arm for hosts that run passes inline. The burst
//! semantics are unchanged: N submits while one pass is in flight
//! coalesce into exactly one rerun carrying the newest input (the single
//! pending slot is overwritten, so a third submit replaces the second and
//! is never lost), and the joined caller observes nothing — React's shared
//! promise is `void` with swallowed errors, so the join has no observable
//! completion beyond the rerun itself.
//!
//! ## Mirror rules applied
//!
//! - **Async → sync fold (the T040 precedent)**: each `await`ed invoke is
//!   one seam call returning `Result<T, String>` (`Err` is the rejection's
//!   display message — the `AiSessionBackend` convention). The loop's
//!   `try`/`catch` becomes `finish`'s outcome parameter: received and
//!   dropped on purpose, so a failed pass advances the machine exactly
//!   like a successful one.
//! - **The `typeof` guards**: `typeof queryCommands?.getQueryHistoryPage
//!   !== 'function' || typeof aiCommands?.memoryExtractCandidates !==
//!   'function'` folds into the seam's two availability probes; the guard
//!   fires before any call and is the plain `return` (`Ok(())`), not a
//!   rejection.
//! - **`now` handling**: `now ?? Date.now()` is `Option<f64>` with the
//!   wall-clock fallback spelled like `relative_time`'s precedent (that
//!   sibling keeps its read private, so this one spells it out again);
//!   `??` is not a finiteness check, so a non-finite `Some` survives to
//!   the ISO step. `new Date(now - 14d).toISOString()` reuses the public
//!   `epoch_time::iso_from_epoch_ms`; the RangeError an invalid date
//!   throws there is the pass's `Err`.
//! - **Numeric choices**: the two exported constants are `u64` because
//!   the wire input's own `window_days`/`min_occurrences` are
//!   `Option<u64>` — the constants feed the payload without casts.
//!   `HISTORY_LIMIT` stays private (React never exports it) and rides
//!   the same `u64`, as do the page's `limit`/`total` (the query-history
//!   family's `execution_time_ms` precedent).
//! - **Scope shaping asymmetry**: the history read forwards the pair
//!   verbatim (`connectionId: input.connectionId ?? null` — an empty
//!   string stays an empty string, `None` lands as null), while the
//!   extract payload includes the pair only when truthy (the spread
//!   conditionals: `Some("")` is omitted, `Some(" ")` is kept —
//!   truthiness is non-emptiness, not trim).
//! - **Verbatim strings**: the guards trim ([`str::trim`], the same
//!   vocabulary T179 pinned) but the payloads carry the raw `input.sql`
//!   and `entry.sql`; the history filter trims only to test emptiness,
//!   and the sample's `observedAt` is the entry's own `executedAt`.
//! - **Ownership**: `submit` takes the input by value (the pending slot
//!   stores it). `extractOnce` is React-private, but the step-wise host
//!   runs the passes, so the port promotes it — with the loop's catch
//!   moved to `finish`'s dropped outcome.
//! - **No serde on this module's own shapes**: the seam is in-process;
//!   the wire shapes (`AiMemoryExtractionInput`, `AiMemorySqlSample`)
//!   already live in `ai_types` and `QueryHistoryEntry` in
//!   `connection_types` — reused, not forked. `QueryHistoryPage`,
//!   `QueryHistoryPageParams`, and `HistorySort` are lean serde-less
//!   mirrors of the `types/index.ts` shapes the query-history surface
//!   owns (the T213 `types/index.ts` split carries the page); when that
//!   port lands it should adopt or replace them, not fork them.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ai_types::{AiMemoryEntry, AiMemoryExtractionInput, AiMemorySqlSample};
use crate::connection_types::QueryHistoryEntry;
use crate::epoch_time::iso_from_epoch_ms;

/// React `MEMORY_PATTERN_WINDOW_DAYS = 14` — the look-back window both the
/// history read and the extractor request are cut to. The host applies
/// the same window; keeping it here makes the request explicit.
pub const MEMORY_PATTERN_WINDOW_DAYS: u64 = 14;

/// React `MEMORY_PATTERN_MIN_OCCURRENCES = 3` — the occurrence count the
/// extractor needs before it records a pattern.
pub const MEMORY_PATTERN_MIN_OCCURRENCES: u64 = 3;

/// React's private `HISTORY_LIMIT = 100` — the single history page the
/// pass reads. Private here too: React never exports it.
const HISTORY_LIMIT: u64 = 100;

/// React's inline `new Date(now - MEMORY_PATTERN_WINDOW_DAYS * 24 * 60 *
/// 60 * 1000).toISOString()` — the pure window math, named because the
/// pass and the tests share it. `None` is the RangeError `toISOString`
/// throws on an invalid date (a non-finite or out-of-range `now`), which
/// the loop's catch — here the pass's `Err` — swallows. Reuses the public
/// `epoch_time::iso_from_epoch_ms` rather than forking its arithmetic.
fn since_iso(now: f64) -> Option<String> {
    iso_from_epoch_ms(now - MEMORY_PATTERN_WINDOW_DAYS as f64 * 24.0 * 60.0 * 60.0 * 1000.0)
}

/// React's `Date.now()` fallback — the wall clock in epoch milliseconds.
/// The same read `relative_time` spells (that sibling keeps its copy
/// private, so this module spells it out again rather than widening a
/// sibling's surface for it).
fn real_clock_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}

/// The two command surfaces `lib/aiMemoryPatterns.ts` consumes — the
/// paged history read off `commands/query` and the extraction request off
/// `commands/ai` (both commands segments, not ported). One trait fuses
/// them because this module is their only shared caller.
///
/// React's promises map to `Result` exactly the way the T040 sessions
/// port mapped `aiCommands.sessions*` and the T179 correction port mapped
/// `aiCommands.memory*`: `Ok` is the invoke's resolved value, `Err(String)`
/// is the rejection's display message. The two availability probes are
/// React's `typeof … === 'function'` guards: a host whose surface lacks
/// the command answers `false`, and the pass never issues the call (the
/// guard's plain `return`, not a rejection). `memory_extract_candidates`
/// resolves with the entries it recorded; this module discards that list
/// (React awaits it and drops it too). **Ownership**: the commands/query
/// and commands/ai port tasks own the real adapters; when they land they
/// should implement this seam rather than fork it.
pub trait MemoryPatternCommands {
    /// `typeof queryCommands?.getQueryHistoryPage === 'function'`.
    fn history_available(&self) -> bool;
    /// `typeof aiCommands?.memoryExtractCandidates === 'function'`.
    fn extraction_available(&self) -> bool;
    /// `queryCommands.getQueryHistoryPage(opts)` — await → `Result`.
    fn get_query_history_page(
        &self,
        params: &QueryHistoryPageParams,
    ) -> Result<QueryHistoryPage, String>;
    /// `aiCommands.memoryExtractCandidates(input)` — await → `Result`.
    fn memory_extract_candidates(
        &self,
        input: &AiMemoryExtractionInput,
    ) -> Result<Vec<AiMemoryEntry>, String>;
}

wire_enum! {
    /// React `HistorySort = 'recent' | 'oldest' | 'slowest'`
    /// (`types/index.ts`) — the paged history read's backend sort order. A
    /// lean, serde-less mirror: this module only ever sends `Recent`, and the
    /// union's real home is the query-history surface (the T213
    /// `types/index.ts` split) — promote it there when that task lands.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum HistorySort {
        /// The commands wrapper's own fallback (`order ?? 'recent'`), hence
        /// this port's [`Default`] arm.
        #[default]
        Recent => "recent",
        Oldest => "oldest",
        Slowest => "slowest",
    }
}

/// React `getQueryHistoryPage`'s opts object — the five filters this
/// module exercises, mirrored as an in-process call parameter (no serde:
/// nothing here crosses a boundary; the commands/query adapter converts
/// at its edge). The scope pair is the verbatim `?? null` forwarding — an
/// empty string stays an empty string, `None` lands as null. The
/// command's `schema`/`search` filters stay with the commands/query port:
/// this seam mirrors only the call `aiMemoryPatterns.ts` makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistoryPageParams {
    pub limit: u64,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub since: Option<String>,
    pub order: HistorySort,
}

/// React `QueryHistoryPage` — one page of history plus the count the
/// filter matched before the page was cut. This module reads `entries`
/// only (React ignores `total` here exactly the same way); the field
/// rides anyway because it is the command's own contract. Lean
/// serde-less mirror with the same owner as [`HistorySort`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryHistoryPage {
    pub entries: Vec<QueryHistoryEntry>,
    pub total: u64,
}

/// React's `MemoryPatternExtractionInput` — what the execution-complete
/// seam hands the extraction hook: the SQL that just ran, the scope it
/// ran under, the auto-learn switch, and an optional clock read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryPatternExtractionInput {
    pub sql: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    /// Mirrors the two T13 memory switches; off means no extraction at
    /// all.
    pub auto_learn: bool,
    /// `now?: number` — epoch milliseconds; `None` is React's `undefined`
    /// and falls back to the wall clock inside the pass.
    pub now: Option<f64>,
}

/// React's private `scopeKey` — `connectionId ?? ''`, U+0000, `database
/// ?? ''`. The NUL separator is React's own; ids containing U+0000 would
/// collide exactly like the React module's, so the hazard is inherited,
/// not fixed. Callers treat the key as an opaque token handed from
/// `submit` to `finish`.
fn scope_key(input: &MemoryPatternExtractionInput) -> String {
    format!(
        "{}\u{0}{}",
        input.connection_id.as_deref().unwrap_or(""),
        input.database.as_deref().unwrap_or("")
    )
}

/// React's private `extractOnce` — one full pass: read the recent
/// successful history for the scope, then hand it plus the current SQL to
/// the extractor. Errors propagate (the promise loop's `catch` — the
/// scheduler's `finish` — is the swallow point), so the caller sees the
/// rejection's message and the machine still advances.
pub fn extract_once<B: MemoryPatternCommands>(
    commands: &B,
    input: &MemoryPatternExtractionInput,
) -> Result<(), String> {
    // React: `typeof queryCommands?.getQueryHistoryPage !== 'function' ||
    // typeof aiCommands?.memoryExtractCandidates !== 'function'` — the
    // plain `return`, not a rejection, and before any clock read.
    if !commands.history_available() || !commands.extraction_available() {
        return Ok(());
    }
    // React: `const now = input.now ?? Date.now();` — `??` only, so a
    // non-finite `Some` survives to the ISO step below.
    let now = input.now.unwrap_or_else(real_clock_ms);
    // React: `new Date(now - MEMORY_PATTERN_WINDOW_DAYS * 24*60*60*1000)
    // .toISOString()` — the RangeError an invalid date throws is the
    // pass's `Err`, before any host call.
    let since = since_iso(now).ok_or_else(|| "invalid `now` for the pattern window".to_owned())?;
    // React: `queryCommands.getQueryHistoryPage({ limit: HISTORY_LIMIT,
    // connectionId: input.connectionId ?? null, database:
    // input.database ?? null, since, order: 'recent' })` — the scope pair
    // verbatim, never truthiness.
    let page = commands.get_query_history_page(&QueryHistoryPageParams {
        limit: HISTORY_LIMIT,
        connection_id: input.connection_id.clone(),
        database: input.database.clone(),
        since: Some(since),
        order: HistorySort::Recent,
    })?;
    // React: `page.entries.filter((entry) => entry.success &&
    // entry.sql.trim().length > 0).map((entry) => ({ sql: entry.sql,
    // observedAt: entry.executedAt }))` — trim only tests emptiness; the
    // sample's own fields ride raw.
    let history = page
        .entries
        .iter()
        .filter(|entry| entry.success && !entry.sql.trim().is_empty())
        .map(|entry| AiMemorySqlSample {
            sql: entry.sql.clone(),
            observed_at: entry.executed_at.clone(),
        })
        .collect::<Vec<_>>();
    // React: `aiCommands.memoryExtractCandidates({ sql: input.sql,
    // ...(input.connectionId ? { connectionId: input.connectionId } : {}),
    // ...(input.database ? { database: input.database } : {}), history,
    // windowDays: MEMORY_PATTERN_WINDOW_DAYS, minOccurrences:
    // MEMORY_PATTERN_MIN_OCCURRENCES })` — the scope pair rides only when
    // truthy; the resolved candidate list is awaited and dropped, like
    // the rejection.
    commands.memory_extract_candidates(&AiMemoryExtractionInput {
        sql: input.sql.clone(),
        connection_id: input.connection_id.clone().filter(|id| !id.is_empty()),
        database: input
            .database
            .clone()
            .filter(|database| !database.is_empty()),
        history: Some(history),
        window_days: Some(MEMORY_PATTERN_WINDOW_DAYS),
        min_occurrences: Some(MEMORY_PATTERN_MIN_OCCURRENCES),
        model_output_json: None,
    })?;
    Ok(())
}

/// What [`MemoryPatternScheduler::submit`] decided — the three arms of
/// React's `extractMemoryPatternsIfNeeded` entry.
#[derive(Clone, Debug, PartialEq)]
pub enum SubmitDecision {
    /// No pass in flight for the scope: run one `extract_once` pass with
    /// this input now, then report it finished.
    Run {
        /// The opaque scope token `finish` wants back.
        key: String,
        /// The loop's first `next`.
        input: MemoryPatternExtractionInput,
    },
    /// A pass is in flight for the scope: the input took the single
    /// pending slot (the newest wins) and the caller joined the in-flight
    /// pass — which observes nothing, because React's shared promise is
    /// `void` with swallowed errors; the eventual rerun carrying this
    /// input is the only observable.
    Coalesced,
    /// The off-switch or blank-SQL guard: nothing ran and no state
    /// changed (React's resolved `Promise.resolve()` return).
    Skipped,
}

/// React's two module-level maps made explicit — the `inFlight` promise
/// per scope and the single `pending` follow-up slot. React's module
/// singleton becomes a construction-time choice: the host holds one
/// instance beside its [`MemoryPatternCommands`] seam and drives it
/// step-wise (see the module docs for the promise-loop trade).
#[derive(Debug, Default)]
pub struct MemoryPatternScheduler {
    /// React's `inFlight` — one running pass per scope key; the promise
    /// itself is unobservable (`void`, errors swallowed), so only
    /// membership remains.
    in_flight: HashSet<String>,
    /// React's `pending` — the single follow-up slot per scope; a newer
    /// submit overwrites an older one (the newest wins, the dropped
    /// middle is by design).
    pending: HashMap<String, MemoryPatternExtractionInput>,
}

impl MemoryPatternScheduler {
    /// React's `extractMemoryPatternsIfNeeded` submit half — the guard,
    /// the in-flight check, the pending overwrite, folded into one
    /// decision.
    pub fn submit(&mut self, input: MemoryPatternExtractionInput) -> SubmitDecision {
        // React: `if (!input.autoLearn || input.sql.trim().length === 0)
        // return Promise.resolve();` — the empty-string falsy arm on the
        // trimmed SQL (`str::trim`, the same vocabulary T179 pinned).
        if !input.auto_learn || input.sql.trim().is_empty() {
            return SubmitDecision::Skipped;
        }
        let key = scope_key(&input);
        // React: `const current = inFlight.get(key); if (current) {
        // pending.set(key, input); return current; }` — the newest input
        // takes the one follow-up slot; the join itself is unobservable.
        if self.in_flight.contains(&key) {
            self.pending.insert(key, input);
            return SubmitDecision::Coalesced;
        }
        // React: `inFlight.set(key, task)` — the pass starts with this
        // input as the loop's first `next`.
        self.in_flight.insert(key.clone());
        SubmitDecision::Run { key, input }
    }

    /// React's loop tail — the pass for `key` completed. The `_outcome`
    /// is the loop's `catch`: received and dropped on purpose, so a
    /// failed pass advances exactly like a successful one (a rejection
    /// never blocks the next attempt and never reaches the query). The
    /// return is the queued rerun when a newer input coalesced behind the
    /// pass; `None` means the scope went idle.
    pub fn finish(
        &mut self,
        key: &str,
        _outcome: Result<(), String>,
    ) -> Option<MemoryPatternExtractionInput> {
        // React: `const queued = pending.get(key); if (!queued) {
        // inFlight.delete(key); return; } pending.delete(key); next =
        // queued;` — a stray finish on an idle key stays a no-op, like
        // `Map.delete` tolerating a missing entry.
        match self.pending.remove(key) {
            Some(queued) => Some(queued),
            None => {
                self.in_flight.remove(key);
                None
            }
        }
    }
}

/// React's `extractMemoryPatternsIfNeeded` — the whole promise loop for a
/// host that runs passes inline: submit, run the pass, close it out, and
/// rerun once with the newest queued input if any coalesced behind it.
/// The loop's `catch` is the swallowed `extract_once` outcome handed to
/// `finish`; the joined callers observe nothing (React's shared `void`
/// promise with swallowed errors).
///
/// Under the exclusive `&mut` borrow no second submit can interleave, so
/// the drain is provably single-pass — the rerun tail exists for the
/// step-wise host that interleaves submits between `submit` and
/// `finish`, and keeping the loop's shape here makes both arms identical.
pub fn extract_memory_patterns_if_needed<B: MemoryPatternCommands>(
    commands: &B,
    scheduler: &mut MemoryPatternScheduler,
    input: &MemoryPatternExtractionInput,
) {
    // React: the two guard arms fold to the resolved promise; only a
    // started pass reaches the loop.
    if let SubmitDecision::Run { key, input } = scheduler.submit(input.clone()) {
        let mut next = input;
        loop {
            // React: `try { await extractOnce(next); } catch { … }` — the
            // outcome is reported to and dropped by `finish` below.
            let outcome = extract_once(commands, &next);
            // React: `const queued = pending.get(key); if (!queued) {
            // inFlight.delete(key); return; } pending.delete(key); next =
            // queued;` — the newest queued input reruns; none ends the
            // loop and frees the scope.
            match scheduler.finish(&key, outcome) {
                Some(queued) => next = queued,
                None => return,
            }
        }
    }
}

#[cfg(test)]
mod tests;
