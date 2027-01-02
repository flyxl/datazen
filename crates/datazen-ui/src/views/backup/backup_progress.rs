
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

#[derive(Clone, Debug, Default)]
pub struct BackupLogPump {
    lines: Vec<String>,
}

impl BackupLogPump {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn reset(&mut self, initial: Vec<String>) {
        self.lines = initial;
    }

    pub fn push(&mut self, line: &str) {
        self.lines = append_progress_log(&self.lines, line);
    }

    pub fn flush(&mut self) {}
}
