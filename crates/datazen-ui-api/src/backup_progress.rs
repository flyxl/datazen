
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BackupProgressPhase {
    #[default]
    Object,
    Writing,
    Done,
}

pub type BackupProgress = BackupProgressValues<u64>;

pub use BackupProgressPhase as BackupDumpPhase;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupProgressValues<N> {
    pub current: N,
    pub total: N,
    pub object_name: String,
    pub phase: BackupDumpPhase,
}

pub type BackupProgressPayload = BackupProgressValues<i64>;

pub const KEY_PROGRESS_WRITING: &str = "backup.progressWriting";
pub const KEY_SUCCESS: &str = "backup.success";
pub const KEY_PROGRESS_OBJECT: &str = "backup.progressObject";
pub const KEY_PROGRESS_PREPARING: &str = "backup.progressPreparing";
pub const KEY_RESTORE_SUCCESS: &str = "backup.restoreSuccess";
pub const KEY_RESTORE_PREPARING: &str = "backup.restorePreparing";
pub const KEY_RESTORE_PROGRESS: &str = "backup.restoreProgress";
pub const KEY_RESTORING: &str = "backup.restoring";
pub const KEY_LOG_OMITTED: &str = "backup.logOmitted";

pub trait Translate {
    fn translate(&self, key: &str, params: &[(&str, String)]) -> String;
}

impl<F> Translate for F
where
    F: Fn(&str, &[(&str, String)]) -> String,
{
    fn translate(&self, key: &str, params: &[(&str, String)]) -> String {
        self(key, params)
    }
}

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

pub const MAX_PROGRESS_LOG_LINES: usize = 1500;
pub const MAX_PROGRESS_LOG_CHARS: usize = 256 * 1024;
const MAX_LINE_CHARS: usize = 4096;
const LOG_HEAD_KEEP: usize = 100;
const LOG_TAIL_KEEP: usize = MAX_PROGRESS_LOG_LINES - LOG_HEAD_KEEP - 1;

fn total_chars(lines: &[String]) -> usize {
    lines.iter().map(String::len).sum()
}

fn omitted_label(omitted: usize, t: Option<&dyn Translate>) -> String {
    match t {
        Some(t) => t.translate(KEY_LOG_OMITTED, &[("count", omitted.to_string())]),
        None => format!("… {omitted} lines omitted …"),
    }
}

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

fn trim_progress_log(lines: &mut Vec<String>, t: Option<&dyn Translate>) {
    if lines.len() <= MAX_PROGRESS_LOG_LINES && total_chars(&lines) <= MAX_PROGRESS_LOG_CHARS {
        return;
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
    let mut omitted = tail_start - head_end;
    if omitted > 0 {
        for line in &lines[head_end..tail_start] {
            if let Some(n) = omitted_count(line) {
                omitted = omitted.saturating_add(n.saturating_sub(1));
            }
        }
    }
    if omitted > 0 {
        drop(lines.splice(
            head_end..tail_start,
            std::iter::once(omitted_label(omitted, t)),
        ));
    }
}

pub fn append_progress_log(lines: &[String], next: &str, t: Option<&dyn Translate>) -> Vec<String> {
    let mut out = lines.to_vec();
    append_progress_log_in_place(&mut out, next, t);
    out
}

pub fn append_progress_log_in_place(lines: &mut Vec<String>, next: &str, t: Option<&dyn Translate>) {
    let trimmed = next.trim();
    if trimmed.is_empty() || lines.last().is_some_and(|last| last == trimmed) {
        return;
    }
    lines.push(trim_line(trimmed));
    trim_progress_log(lines, t);
}

#[derive(Clone, Debug, Default)]
pub struct ProgressLogPump {
    lines: Vec<String>,
}

impl ProgressLogPump {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn reset(&mut self, initial: Vec<String>) {
        self.lines = initial;
    }

    pub fn push(&mut self, line: &str, t: Option<&dyn Translate>) {
        append_progress_log_in_place(&mut self.lines, line, t);
    }

    pub fn flush(&mut self) {}
}

#[cfg(test)]
mod tests;
