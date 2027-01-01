use super::*;

#[test]
fn unsigned_host_counts_keep_their_full_range() {
    let progress = crate::BackupProgress {
        current: 1_u64 << 63,
        total: u64::MAX,
        object_name: "客户".into(),
        phase: BackupDumpPhase::Object,
    };
    assert_eq!(backup_progress_ratio(&progress), 0.5);
    let show = |_: &str, args: &[(&str, String)]| format!("{}/{}", args[1].1, args[2].1);
    let label = "9223372036854775808/18446744073709551615";
    assert_eq!(format_backup_progress(&progress, &show), label);
    assert_eq!(format_restore_progress(&progress, &show), label);
}

#[test]
fn invalid_omission_counts_in_log_entries_cannot_overflow() {
    let mut lines = vec![String::from("entry"); MAX_PROGRESS_LOG_LINES];
    lines[LOG_HEAD_KEEP] = String::from("… 0 skipped …");
    lines[LOG_HEAD_KEEP + 1] = format!("… {} skipped …", usize::MAX);
    let retained = append_progress_log(&lines, "final", None);
    assert_eq!(retained.len(), MAX_PROGRESS_LOG_LINES);
    assert_eq!(
        retained[LOG_HEAD_KEEP],
        format!("… {} lines omitted …", usize::MAX)
    );
    assert_eq!(retained.last().map(String::as_str), Some("final"));
}

/// A `Translate` that records each `(key, params)` call in a shared buffer
/// and echoes the key. Its `backup.logOmitted` arm returns React's English
/// fallback so omission markers can be recognized by `omitted_count` in
/// the trimming tests.
struct Recording<'a> {
    calls: &'a std::cell::RefCell<Vec<(String, Vec<(String, String)>)>>,
}

impl Translate for Recording<'_> {
    fn translate(&self, key: &str, params: &[(&str, String)]) -> String {
        self.calls.borrow_mut().push((
            key.to_owned(),
            params
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        ));
        if key == KEY_LOG_OMITTED {
            let count = params
                .iter()
                .find(|(k, _)| *k == "count")
                .map(|(_, v)| v.as_str())
                .unwrap_or("0");
            return format!("… {count} lines omitted …");
        }
        key.to_owned()
    }
}

fn echo(key: &str, _params: &[(&str, String)]) -> String {
    key.to_owned()
}

fn payload(phase: BackupDumpPhase, current: i64, total: i64, name: &str) -> BackupProgressPayload {
    BackupProgressPayload {
        current,
        total,
        object_name: name.to_owned(),
        phase,
    }
}

// ---- format_backup_progress ------------------------------------------

#[test]
fn backup_format_picks_writing_then_done_first() {
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Writing, 1, 2, "orders"), &echo),
        KEY_PROGRESS_WRITING
    );
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Done, 1, 2, "orders"), &echo),
        KEY_SUCCESS
    );
}

#[test]
fn backup_format_object_requires_positive_total_and_nonempty_name() {
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Object, 1, 2, "orders"), &echo),
        KEY_PROGRESS_OBJECT
    );
    // total == 0 -> fallback even with a name.
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Object, 1, 0, "orders"), &echo),
        KEY_PROGRESS_PREPARING
    );
    // negative total -> fallback.
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Object, 1, -3, "orders"), &echo),
        KEY_PROGRESS_PREPARING
    );
    // empty name -> fallback even with a total.
    assert_eq!(
        format_backup_progress(&payload(BackupDumpPhase::Object, 1, 2, ""), &echo),
        KEY_PROGRESS_PREPARING
    );
}

#[test]
fn backup_format_object_passes_name_current_total_as_strings() {
    let calls = std::cell::RefCell::new(Vec::new());
    let t = Recording { calls: &calls };
    let result = format_backup_progress(
        &payload(BackupDumpPhase::Object, 2, 5, "orders"),
        &t as &dyn Translate,
    );
    assert_eq!(result, KEY_PROGRESS_OBJECT);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, KEY_PROGRESS_OBJECT);
    assert_eq!(
        calls[0].1,
        vec![
            ("name".to_owned(), "orders".to_owned()),
            ("current".to_owned(), "2".to_owned()),
            ("total".to_owned(), "5".to_owned()),
        ]
    );
}

#[test]
fn default_payload_falls_back_to_preparing() {
    let out = format_backup_progress(&BackupProgressPayload::default(), &echo);
    assert_eq!(out, KEY_PROGRESS_PREPARING);
}

// ---- backup_progress_ratio -------------------------------------------

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "expected {b}, got {a}");
}

#[test]
fn ratio_pins_phase_constants() {
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Done, 0, 0, "")),
        1.0,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Writing, 0, 0, "")),
        0.95,
    );
}

#[test]
fn ratio_with_zero_or_negative_total_uses_log_fallback() {
    // current <= 0 -> 0 for both total == 0 and negative total.
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 0, 0, "")),
        0.0,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, -3, 0, "")),
        0.0,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, -3, -7, "")),
        0.0,
    );
    // current = 9 -> 0.12 + log10(10)/5 = 0.32.
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 9, 0, "")),
        0.32,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 9, -5, "")),
        0.32,
    );
    // The 0.9 cap kicks in for a large current.
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 100_000, 0, "")),
        0.9,
    );
}

#[test]
fn ratio_with_real_total_is_current_over_total_capped_at_094() {
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 1, 4, "")),
        0.25,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 3, 4, "")),
        0.75,
    );
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, 100, 50, "")),
        0.94,
    );
    // Negative current with a positive total is a (negative) raw ratio,
    // still under the cap — pinned to the JS arithmetic, not clamped at 0.
    close(
        backup_progress_ratio(&payload(BackupDumpPhase::Object, -1, 4, "")),
        -0.25,
    );
}

// ---- format_restore_progress -----------------------------------------

#[test]
fn restore_format_picks_phase_keys_first() {
    assert_eq!(
        format_restore_progress(&payload(BackupDumpPhase::Done, 1, 2, "x"), &echo),
        KEY_RESTORE_SUCCESS
    );
    assert_eq!(
        format_restore_progress(&payload(BackupDumpPhase::Writing, 1, 2, "x"), &echo),
        KEY_RESTORE_PREPARING
    );
}

#[test]
fn restore_format_uses_ellipsis_for_unknown_total() {
    let calls = std::cell::RefCell::new(Vec::new());
    let t = Recording { calls: &calls };
    let result = format_restore_progress(
        &payload(BackupDumpPhase::Object, 7, 0, "dump.sql"),
        &t as &dyn Translate,
    );
    assert_eq!(result, KEY_RESTORE_PROGRESS);
    let calls = calls.borrow();
    assert_eq!(calls[0].1[2], ("total".to_owned(), "…".to_owned()));
    assert_eq!(calls[0].1[0], ("name".to_owned(), "dump.sql".to_owned()));
    assert_eq!(calls[0].1[1], ("current".to_owned(), "7".to_owned()));
}

#[test]
fn restore_format_uses_numeric_total_when_known() {
    let calls = std::cell::RefCell::new(Vec::new());
    let t = Recording { calls: &calls };
    format_restore_progress(
        &payload(BackupDumpPhase::Object, 2, 5, "dump.sql"),
        &t as &dyn Translate,
    );
    let calls = calls.borrow();
    assert_eq!(calls[0].1[2], ("total".to_owned(), "5".to_owned()));
}

#[test]
fn restore_format_empty_name_falls_back_to_restoring() {
    assert_eq!(
        format_restore_progress(&payload(BackupDumpPhase::Object, 1, 2, ""), &echo),
        KEY_RESTORING
    );
    assert_eq!(
        format_restore_progress(&BackupProgressPayload::default(), &echo),
        KEY_RESTORING
    );
}

// ---- append_progress_log ---------------------------------------------

#[test]
fn append_drops_blank_and_consecutive_duplicate_lines() {
    let lines: Vec<String> = Vec::new();
    let lines = append_progress_log(&lines, "   ", None);
    assert!(lines.is_empty(), "blank lines are ignored");
    let lines = append_progress_log(&lines, "  hello  ", None);
    assert_eq!(lines, ["hello"]);
    let lines = append_progress_log(&lines, " hello ", None);
    assert_eq!(
        lines,
        ["hello"],
        "trimmed duplicate of the last line is ignored"
    );
    let lines = append_progress_log(&lines, "world", None);
    assert_eq!(lines, ["hello", "world"]);
}

#[test]
fn append_truncates_an_oversized_line() {
    let long = "x".repeat(5000);
    let lines = append_progress_log(&[], &long, None);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].ends_with("… (truncated)"));
    assert!(lines[0].starts_with(&"x".repeat(4096)));
}

#[test]
fn append_truncates_multibyte_line_on_a_char_boundary() {
    let long = "你".repeat(2000);
    let lines = append_progress_log(&[], &long, None);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].ends_with("… (truncated)"));
    // Still valid UTF-8 (it is a String); no mid-character slice panic.
    assert_eq!(lines[0].chars().last(), Some(')'));
}

#[test]
fn append_bounds_to_the_line_budget_with_an_omission_marker() {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..1501 {
        lines = append_progress_log(&lines, &format!("line-{i:04}"), None);
    }
    assert_eq!(lines.len(), MAX_PROGRESS_LOG_LINES);
    assert_eq!(lines[99], "line-0099");
    assert_eq!(lines[100], "… 2 lines omitted …");
    assert_eq!(lines[101], "line-0102");
    assert_eq!(lines.last().unwrap(), "line-1500");
}

#[test]
fn append_carries_an_earlier_marker_count_forward() {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..1501 {
        lines = append_progress_log(&lines, &format!("line-{i:04}"), None);
    }
    assert_eq!(lines[100], "… 2 lines omitted …");
    lines = append_progress_log(&lines, "line-1501", None);
    assert_eq!(lines.len(), MAX_PROGRESS_LOG_LINES);
    // The dropped lines are the old marker ("… 2 …") plus one line, so
    // the new marker reports 2 + (2 - 1) = 3.
    assert_eq!(lines[100], "… 3 lines omitted …");
    assert_eq!(lines[101], "line-0103");
    assert_eq!(lines.last().unwrap(), "line-1501");
}

#[test]
fn append_bounds_to_the_character_budget_and_keeps_the_newest() {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..1600 {
        let line = format!("{i:04}{}", "x".repeat(196));
        assert_eq!(line.len(), 200);
        lines = append_progress_log(&lines, &line, None);
    }
    assert!(lines.len() < 1600);
    assert_eq!(lines[100], "… 290 lines omitted …");
    assert!(lines.last().unwrap().starts_with("1599"));
    assert!(total_chars(&lines) <= MAX_PROGRESS_LOG_CHARS);
}

#[test]
fn append_uses_the_injected_translator_for_the_marker() {
    let calls = std::cell::RefCell::new(Vec::new());
    let t = Recording { calls: &calls };
    let mut lines: Vec<String> = Vec::new();
    for i in 0..1501 {
        lines = append_progress_log(&lines, &format!("line-{i:04}"), Some(&t as &dyn Translate));
    }
    assert_eq!(lines[100], "… 2 lines omitted …");
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, KEY_LOG_OMITTED);
    assert_eq!(calls[0].1, vec![("count".to_owned(), "2".to_owned())]);
}

// ---- ProgressLogPump --------------------------------------------------

#[test]
fn pump_reset_push_and_flush() {
    let mut pump = ProgressLogPump::new();
    assert!(pump.lines().is_empty());
    pump.reset(vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(pump.lines(), ["a", "b"]);
    pump.push("c", None);
    assert_eq!(pump.lines(), ["a", "b", "c"]);
    pump.push(" c ", None);
    assert_eq!(pump.lines(), ["a", "b", "c"], "duplicate is dropped");
    pump.flush();
    assert_eq!(
        pump.lines(),
        ["a", "b", "c"],
        "flush is a no-op in immediate mode"
    );
}
