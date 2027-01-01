//! Backup / restore progress formatting and log bounding — ported from React
//! `packages/frontend/src/lib/backupProgress.ts` (task T310, seg2 lib layer).
//!
//! Every item React's `useI18n` / `getTranslation` hands to `formatBackupProgress`
//! and friends is a pure derivation: choose an i18n key, choose its params, or
//! compute a `0.0..=1.0` ratio, with no Rune tree and no state. The `t` callback
//! ([`Translate`]) is the Rust twin of React's `(key, params?) => string`, so a
//! host supplies its own i18n implementation and the tests can pin exactly
//! which key and params each branch selects.
//!
//! [`ProgressLogPump`] is `createProgressLogPump` without the 80 ms timer:
//! Rune renders immediate-mode, so a push is visible at once and `flush` is a
//! no-op kept only so the React call sites stay 1:1. The log bounds are the
//! React ones verbatim — see [`MAX_PROGRESS_LOG_LINES`] and the in-file tests.

/// React `BackupDumpPhase` (`lib/backupProgress.ts:3`):
/// `'object' | 'writing' | 'done'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BackupProgressPhase {
    #[default]
    Object,
    Writing,
    Done,
}

/// Native backup progress uses unsigned counters from the host.
pub type BackupProgress = BackupProgressValues<u64>;

pub use BackupProgressPhase as BackupDumpPhase;

/// Host counters cover all of u64. The signed API also accepts negative
/// values for unknown totals. Compare in i128 so neither loses precision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupProgressValues<N> {
    pub current: N,
    pub total: N,
    pub object_name: String,
    pub phase: BackupDumpPhase,
}

pub type BackupProgressPayload = BackupProgressValues<i64>;

/// The subset of i18n keys this file can ask for — the literal strings from
/// `backupProgress.ts`. Exposed so hosts and tester can pin the exact contract.
pub const KEY_PROGRESS_WRITING: &str = "backup.progressWriting";
pub const KEY_SUCCESS: &str = "backup.success";
pub const KEY_PROGRESS_OBJECT: &str = "backup.progressObject";
pub const KEY_PROGRESS_PREPARING: &str = "backup.progressPreparing";
pub const KEY_RESTORE_SUCCESS: &str = "backup.restoreSuccess";
pub const KEY_RESTORE_PREPARING: &str = "backup.restorePreparing";
pub const KEY_RESTORE_PROGRESS: &str = "backup.restoreProgress";
pub const KEY_RESTORING: &str = "backup.restoring";
pub const KEY_LOG_OMITTED: &str = "backup.logOmitted";

/// The translation callback, Rust twin of React's `TFunc`. `params` is empty
/// for no-argument keys; entries are already stringified, mirroring the values
/// React passes (numbers as decimal text, `'…'` verbatim for an unknown total).
pub trait Translate {
    fn translate(&self, key: &str, params: &[(&str, String)]) -> String;
}

/// Any closure accepting `(key, params)` is a [`Translate`], so hosts and tests
/// can pass one directly wherever a `&dyn Translate` is expected.
impl<F> Translate for F
where
    F: Fn(&str, &[(&str, String)]) -> String,
{
    fn translate(&self, key: &str, params: &[(&str, String)]) -> String {
        self(key, params)
    }
}

/// `formatBackupProgress`: the status line for a backup progress payload.
///
/// Branch order matters and is pinned: `writing` first, then `done`, then the
/// object line only when `total > 0` **and** the object name is non-empty;
/// otherwise the preparing fallback.
pub fn format_backup_progress<N: Copy + Into<i128>>(
    payload: &BackupProgressValues<N>,
    t: &dyn Translate,
) -> String {
    match payload.phase {
        BackupDumpPhase::Writing => t.translate(KEY_PROGRESS_WRITING, &[]),
        BackupDumpPhase::Done => t.translate(KEY_SUCCESS, &[]),
        BackupDumpPhase::Object => {
            if payload.total.into() > 0 && !payload.object_name.is_empty() {
                t.translate(
                    KEY_PROGRESS_OBJECT,
                    &[
                        ("name", payload.object_name.clone()),
                        ("current", payload.current.into().to_string()),
                        ("total", payload.total.into().to_string()),
                    ],
                )
            } else {
                t.translate(KEY_PROGRESS_PREPARING, &[])
            }
        }
    }
}

/// `backupProgressRatio`: the progress-bar fill, `0.0..=1.0`.
///
/// `done` and `writing` pin `1.0` / `0.95`. With an unknown/zero `total` the
/// ratio grows logarithmically with `current` (capped at `0.9`); with a real
/// total it is `current / total` capped at `0.94` so the bar never reads full
/// before the `writing`/`done` phase takes over.
pub fn backup_progress_ratio<N: Copy + Into<i128>>(payload: &BackupProgressValues<N>) -> f64 {
    match payload.phase {
        BackupDumpPhase::Done => 1.0,
        BackupDumpPhase::Writing => 0.95,
        BackupDumpPhase::Object => {
            let current: i128 = payload.current.into();
            let total: i128 = payload.total.into();
            if total > 0 {
                (current as f64 / total as f64).min(0.94)
            } else if current > 0 {
                (0.12 + (current as f64 + 1.0).log10() / 5.0).min(0.9)
            } else {
                0.0
            }
        }
    }
}

/// `formatRestoreProgress`: the status line for a restore progress payload.
///
/// Unlike the backup form, an object line is emitted whenever the object name
/// is non-empty, and an unknown total renders as the single char `…` (React's
/// `total: '…'` branch) rather than falling back to the preparing key.
pub fn format_restore_progress<N: Copy + Into<i128>>(
    payload: &BackupProgressValues<N>,
    t: &dyn Translate,
) -> String {
    match payload.phase {
        BackupDumpPhase::Done => t.translate(KEY_RESTORE_SUCCESS, &[]),
        BackupDumpPhase::Writing => t.translate(KEY_RESTORE_PREPARING, &[]),
        BackupDumpPhase::Object => {
            if !payload.object_name.is_empty() {
                let total = if payload.total.into() > 0 {
                    payload.total.into().to_string()
                } else {
                    "…".to_owned()
                };
                t.translate(
                    KEY_RESTORE_PROGRESS,
                    &[
                        ("name", payload.object_name.clone()),
                        ("current", payload.current.into().to_string()),
                        ("total", total),
                    ],
                )
            } else {
                t.translate(KEY_RESTORING, &[])
            }
        }
    }
}

/// `MAX_PROGRESS_LOG_LINES` (`backupProgress.ts`).
pub const MAX_PROGRESS_LOG_LINES: usize = 1500;
/// `MAX_PROGRESS_LOG_CHARS` (`backupProgress.ts`): 256 KiB hard cap.
pub const MAX_PROGRESS_LOG_CHARS: usize = 256 * 1024;
/// `MAX_LINE_CHARS` (`backupProgress.ts`).
const MAX_LINE_CHARS: usize = 4096;
/// `LOG_HEAD_KEEP` (`backupProgress.ts`): the restore-start lines kept on a trim.
const LOG_HEAD_KEEP: usize = 100;
/// `LOG_TAIL_KEEP` (`backupProgress.ts`): lines − head − one marker.
const LOG_TAIL_KEEP: usize = MAX_PROGRESS_LOG_LINES - LOG_HEAD_KEEP - 1;

fn total_chars(lines: &[String]) -> usize {
    lines.iter().map(String::len).sum()
}

/// `omittedLabel`: the localized `… N lines omitted …` marker. With no `t`
/// (React's optional argument) the English fallback is used verbatim.
fn omitted_label(omitted: usize, t: Option<&dyn Translate>) -> String {
    match t {
        Some(t) => t.translate(KEY_LOG_OMITTED, &[("count", omitted.to_string())]),
        None => format!("… {omitted} lines omitted …"),
    }
}

/// Recognize `OMITTED_MARKER_RE = /^…\s.*?(\d+)/`: a line starting with `…`,
/// then whitespace, then the first run of digits anywhere after it. A count
/// carried in an earlier marker is folded into the next one (see
/// `trimProgressLog`). Rust's `char::is_whitespace` is a hair broader than JS
/// `\s` for a few exotic code points; no caller can produce those here.
fn omitted_count(line: &str) -> Option<usize> {
    let rest = line.strip_prefix('…')?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let digits: String = rest
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<usize>().ok()
}

/// `trimLine`: truncate one oversized line (e.g. a long error dump) to bound
/// memory. `MAX_LINE_CHARS` is a byte index; back off to a UTF-8 char boundary
/// so a multi-byte character is never split (a JS slice counts UTF-16 units,
/// an accepted divergence for these ASCII-dominant log lines).
fn trim_line(line: &str) -> String {
    if line.len() <= MAX_LINE_CHARS {
        return line.to_owned();
    }
    let mut end = MAX_LINE_CHARS.min(line.len());
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (truncated)", &line[..end])
}

/// `trimProgressLog`: bound the log to the head (restore start), one omitted
/// marker, and the tail (newest entries, including any error). The character
/// budget is enforced by dropping the oldest tail lines first, then the head.
fn trim_progress_log(lines: Vec<String>, t: Option<&dyn Translate>) -> Vec<String> {
    if lines.len() <= MAX_PROGRESS_LOG_LINES && total_chars(&lines) <= MAX_PROGRESS_LOG_CHARS {
        return lines;
    }
    let head_count = LOG_HEAD_KEEP.min(lines.len());
    let mut tail_start = lines.len().saturating_sub(LOG_TAIL_KEEP).max(head_count);

    let mut total = total_chars(&lines[..head_count]) + total_chars(&lines[tail_start..]);
    while total > MAX_PROGRESS_LOG_CHARS && tail_start < lines.len() - 1 {
        total -= lines[tail_start].len();
        tail_start += 1;
    }
    let mut head_end = head_count;
    while total > MAX_PROGRESS_LOG_CHARS && head_end > 1 {
        head_end -= 1;
        total -= lines[head_end].len();
    }
    let kept_head = &lines[..head_end];
    let kept_tail = &lines[tail_start..];

    // Count every dropped line, absorbing the count of any earlier marker
    // being dropped so the new marker reports the cumulative total.
    let mut omitted = tail_start - head_end;
    if omitted > 0 {
        for line in &lines[head_end..tail_start] {
            if let Some(n) = omitted_count(line) {
                omitted = omitted.saturating_add(n.saturating_sub(1));
            }
        }
    }
    let mut out = kept_head.to_vec();
    if omitted > 0 {
        out.push(omitted_label(omitted, t));
    }
    out.extend_from_slice(kept_tail);
    out
}

/// `appendProgressLog`: append one line — blank lines and a line identical to
/// the last are dropped, oversized lines are truncated, then the log is
/// trimmed to its line and character budgets.
pub fn append_progress_log(lines: &[String], next: &str, t: Option<&dyn Translate>) -> Vec<String> {
    let trimmed = next.trim();
    if trimmed.is_empty() {
        return lines.to_vec();
    }
    if lines.last().is_some_and(|last| last == trimmed) {
        return lines.to_vec();
    }
    let mut out = lines.to_vec();
    out.push(trim_line(trimmed));
    trim_progress_log(out, t)
}

/// `createProgressLogPump` without its timer. The pump owns the lines;
/// [`reset`](Self::reset) replaces them, [`push`](Self::push) appends through
/// [`append_progress_log`], and [`flush`](Self::flush) is a no-op that keeps
/// the React call sites 1:1. There is no 80 ms batching: a push is visible on
/// the next frame.
#[derive(Clone, Debug, Default)]
pub struct ProgressLogPump {
    lines: Vec<String>,
}

impl ProgressLogPump {
    pub fn new() -> Self {
        Self::default()
    }

    /// The pump's lines, for the caller to copy into the Vm.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// `reset(initial)`: replace the log with `initial`, immediately (React's
    /// `reset` also calls `setLines` at once).
    pub fn reset(&mut self, initial: Vec<String>) {
        self.lines = initial;
    }

    /// `push(line)`: append through [`append_progress_log`].
    pub fn push(&mut self, line: &str, t: Option<&dyn Translate>) {
        self.lines = append_progress_log(&self.lines, line, t);
    }

    /// `flush()`: a no-op here — the caller reads [`lines`](Self::lines) after
    /// every pump step, so there is nothing pending to apply.
    pub fn flush(&mut self) {}
}

#[cfg(test)]
mod tests;
