//! Bind the shared backup and restore progress rules to the active UI language.

use crate::i18n::t;
use crate::views::BackupProgress;
use datazen_ui_api as api;

pub use api::{MAX_PROGRESS_LOG_CHARS, MAX_PROGRESS_LOG_LINES};

fn translate(key: &str, params: &[(&str, String)]) -> String {
    let mut text = t(key).to_owned();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

pub fn format_backup_progress(payload: &BackupProgress) -> String {
    api::format_backup_progress(payload, &translate)
}

pub fn format_restore_progress(payload: &BackupProgress) -> String {
    api::format_restore_progress(payload, &translate)
}

pub fn backup_progress_ratio(payload: &BackupProgress) -> f64 {
    api::backup_progress_ratio(payload)
}

pub fn append_progress_log(lines: &[String], next: &str) -> Vec<String> {
    api::append_progress_log(lines, next, Some(&translate))
}

/// `createProgressLogPump` (`backupProgress.ts`) without its timer:
/// the pump owns the lines; [`BackupLogPump::reset`] replaces them,
/// [`BackupLogPump::push`] appends through [`append_progress_log`],
/// and [`BackupLogPump::flush`] applies them — in Rune that means the
/// caller copies [`BackupLogPump::lines`] into the Vm, so flush is a
/// no-op that exists to keep the React call sites 1:1. There is no
/// 80 ms batching: a push is visible on the next frame.
#[derive(Clone, Debug, Default)]
pub struct BackupLogPump {
    lines: Vec<String>,
}

impl BackupLogPump {
    pub fn new() -> Self {
        Self::default()
    }

    /// The pump's lines, for the caller to copy into the Vm.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// `reset(initial)`: replace the log with `initial`, immediately
    /// (React's `reset` also calls `setLines` at once).
    pub fn reset(&mut self, initial: Vec<String>) {
        self.lines = initial;
    }

    /// `push(line)`: append through [`append_progress_log`].
    pub fn push(&mut self, line: &str) {
        self.lines = append_progress_log(&self.lines, line);
    }

    /// `flush()`: apply the lines. A no-op here — the caller reads
    /// [`BackupLogPump::lines`] after every pump step, so there is
    /// nothing pending to apply.
    pub fn flush(&mut self) {}
}
