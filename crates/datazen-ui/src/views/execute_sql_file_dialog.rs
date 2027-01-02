
use crate::ui::prelude::*;
use std::rc::Rc;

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
pub struct SqlFileRequest {
    pub db_session_id: String,
    pub database: String,
}

crate::state_macros::state_with_defaults! {
    pub struct ExecuteSqlFileHostPort<S> {
        pub on_close: Option<Rc<dyn Fn(&mut S) + 'static>>,
        pub on_execute: Option<Rc<dyn Fn(&mut S, SqlFileRequest) + 'static>>,
        pub on_executed: Option<Rc<dyn Fn(&mut S) + 'static>>,
        pub on_confirm: Option<Rc<dyn Fn(&mut S) -> bool + 'static>>,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecuteSqlFileVm {
    pub open: bool,
    pub connection_name: String,
    pub database: Option<String>,
    pub db_session_id: String,
    pub state: ExecuteSqlFileState,
}

impl Default for ExecuteSqlFileVm {
    fn default() -> Self {
        Self {
            open: false,
            connection_name: String::new(),
            database: None,
            db_session_id: String::new(),
            state: ExecuteSqlFileState::default(),
        }
    }
}

pub fn execute_sql_file_dialog<S: 'static>(
    vm: &ExecuteSqlFileVm,
    dark: bool,
    layer: &mut Vec<El>,
    host: ExecuteSqlFileHostPort<S>,
) {
    build_execute_sql_file_dialog(vm, dark, layer, host, None);
}

pub(crate) fn build_execute_sql_file_dialog<S: 'static>(
    vm: &ExecuteSqlFileVm,
    dark: bool,
    layer: &mut Vec<El>,
    host: ExecuteSqlFileHostPort<S>,
    ask: Option<fn(&mut S, &mut Tx)>,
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
            let on_close = host.on_close.clone();
            let running = vm.state.running;
            move |s: &mut S| {
                if running {
                    return;
                }
                if let Some(on_close) = &on_close {
                    on_close(s);
                }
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
        .on_optional_press(&host.on_close);
    dialog = dialog.footer(cancel.build_keyed(k, format!("{DIALOG_KEY}-cancel")));

    let execute_label = if vm.state.running {
        t("backup.restoring")
    } else {
        t("sqlFile.selectAndRun")
    };
    let disabled = vm.state.running || vm.database.as_deref().map_or(true, str::is_empty);
    let mut execute =
        button::extra_large(execute_label, ButtonVariant::Contrast).disabled(disabled);
    let request = vm.database.as_deref().map(|database| SqlFileRequest {
        db_session_id: vm.db_session_id.clone(),
        database: database.to_owned(),
    });
    if let (Some(on_execute), Some(req)) = (host.on_execute.clone(), request) {
        let on_confirm = host.on_confirm.clone();
        let on_executed = host.on_executed.clone();
        execute = execute.on_press(move |s: &mut S| {
            let confirmed = on_confirm.as_ref().map_or(true, |cb| cb(s));
            if !confirmed {
                return;
            }
            on_execute(s, req.clone());
            if let Some(on_executed) = &on_executed {
                on_executed(s);
            }
        });
    }
    if let Some(ask) = ask.filter(|_| !disabled) {
        execute = execute.on_press(ask);
    }
    let mut execute_button = execute.build_keyed(k, EXECUTE_KEY);
    if let Some(ask) = ask.filter(|_| !disabled) {
        execute_button = crate::ui::dialog::focused_enter(execute_button, EXECUTE_KEY.into(), ask);
    }
    dialog = dialog.footer(
        row()
            .key(format!("{DIALOG_KEY}-confirm"))
            .child(execute_button),
    );

    dialog.build(k, layer);
}
