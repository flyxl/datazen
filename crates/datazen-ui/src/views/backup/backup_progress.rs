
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

pub fn append_progress_log_in_place(lines: &mut Vec<String>, next: &str) {
    api::append_progress_log_in_place(lines, next, Some(&translate));
}
