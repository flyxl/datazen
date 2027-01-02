
use crate::ui::prelude::*;

use crate::icons::{ICON_CHECK, ICON_X};
use crate::ui::dialog::Dialog;

pub const DIALOG_KEY: &str = "content-view-sql-file-dialog";
pub const EXECUTE_KEY: &str = "sql-file-execute";
pub const STATUS_KEY: &str = "sql-file-status";

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum SqlFileStatusKind {
        #[default]
        Idle => "idle",
        Running => "running",
        Success => "success",
        Error => "error",
    }
    pub fn as_str;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecuteSqlFileState {
    pub running: bool,
    pub status_message: String,
    pub status_kind: SqlFileStatusKind,
    pub progress_log: Vec<String>,
}

impl ExecuteSqlFileState {
    pub fn reset(&mut self) {
        self.running = false;
        self.status_message.clear();
        self.status_kind = SqlFileStatusKind::Idle;
        self.progress_log.clear();
    }

    pub fn begin(&mut self, database: Option<&str>) -> bool {
        if database.map_or(true, str::is_empty) {
            return false;
        }
        self.running = true;
        self.status_kind = SqlFileStatusKind::Running;
        self.status_message = t("backup.restoring").to_owned();
        self.progress_log = vec![self.status_message.clone()];
        true
    }

    pub fn apply_progress(&mut self, line: String, done: bool) {
        self.status_message = line.clone();
        if done {
            self.status_kind = SqlFileStatusKind::Success;
        } else if !line.is_empty() {
            self.status_kind = SqlFileStatusKind::Running;
        }
        self.progress_log.push(line);
    }

    pub fn apply_error(&mut self, message: String) {
        self.status_message = message.clone();
        self.status_kind = SqlFileStatusKind::Error;
        self.progress_log.push(message);
    }

    pub fn settle(&mut self) {
        self.running = false;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecuteSqlFileVm {
    pub open: bool,
    pub connection_name: String,
    pub database: Option<String>,
    pub state: ExecuteSqlFileState,
}

impl Default for ExecuteSqlFileVm {
    fn default() -> Self {
        Self {
            open: false,
            connection_name: String::new(),
            database: None,
            state: ExecuteSqlFileState::default(),
        }
    }
}

pub fn build_execute_sql_file_dialog<S: 'static>(
    vm: &ExecuteSqlFileVm,
    dark: bool,
    layer: &mut Vec<El>,
    close: fn(&mut S),
    ask: fn(&mut S, &mut Tx),
) {
    let k = kit(dark);
    let target_label = match vm.database.as_deref() {
        Some(database) => t("sqlFile.targetDatabase").replace("{database}", database),
        None => t("sqlFile.noDatabase").to_owned(),
    };
    let description = format!("{} · {}", vm.connection_name, target_label);

    let mut dialog = Dialog::new(DIALOG_KEY, t("common.executeSqlFile"))
        .open(vm.open)
        .description(description)
        .width(672.0)
        .on_close({
            let running = vm.state.running;
            move |s: &mut S| {
                if running {
                    return;
                }
                close(s);
            }
        });

    if !vm.state.status_message.is_empty() {
        let kind = vm.state.status_kind;
        let mut status = col()
            .key(STATUS_KEY)
            .role("status")
            .label(kind.as_str())
            .w_full()
            .gap(4.0);
        let icon_el = match kind {
            SqlFileStatusKind::Error => Some(icon(&ICON_X, 14.0).color(k.c.danger.fg)),
            SqlFileStatusKind::Success => Some(icon(&ICON_CHECK, 14.0).color(k.c.success.fg)),
            _ => None,
        };
        status.extend_children(icon_el);
        status = status.child(
            text(vm.state.status_message.clone())
                .key(format!("{STATUS_KEY}-text"))
                .font(k.ty.text_xsmall)
                .color(match kind {
                    SqlFileStatusKind::Error => k.c.danger.fg,
                    SqlFileStatusKind::Success => k.c.success.fg,
                    _ => k.c.text_muted,
                })
                .wrap(),
        );
        for (index, line) in vm.state.progress_log.iter().enumerate() {
            status = status.child(
                crate::ui::typography::caption(k, line.clone())
                    .key(format!("{STATUS_KEY}-log-{index}"))
                    .wrap(),
            );
        }
        dialog = dialog.child(status);
    }

    let cancel = button::extra_large(t("common.close"), ButtonVariant::Ghost)
        .disabled(vm.state.running)
        .on_press(close);
    dialog = dialog.footer(cancel.build_keyed(k, format!("{DIALOG_KEY}-cancel")));

    let execute_label = if vm.state.running {
        t("backup.restoring")
    } else {
        t("sqlFile.selectAndRun")
    };
    let disabled = vm.state.running || vm.database.as_deref().map_or(true, str::is_empty);
    let mut execute =
        button::extra_large(execute_label, ButtonVariant::Contrast).disabled(disabled);
    if !disabled {
        execute = execute.on_press(ask);
    }
    let mut execute_button = execute.build_keyed(k, EXECUTE_KEY);
    if !disabled {
        execute_button = crate::ui::dialog::focused_enter(execute_button, EXECUTE_KEY.into(), ask);
    }
    dialog = dialog.footer(
        row()
            .key(format!("{DIALOG_KEY}-confirm"))
            .child(execute_button),
    );

    dialog.build(k, layer);
}
