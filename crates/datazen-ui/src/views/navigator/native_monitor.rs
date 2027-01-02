use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Duration;

use datazen_ui_api::native_navigator_objects::{Attachment, Operation, Pending, Reply};
use datazen_ui_api::{
    update_trend_history, TabKind, TrendPrevSample, TrendSeries, TrendUpdateInput,
};
use rune::{El, Tx};
use serde_json::Value;

use super::native_objects::{begin, receive};
use crate::hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm};
use crate::i18n::{t, with_language};
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::confirm_dialog::{ConfirmDialog, ConfirmKind};
use crate::views::process_list_view::{
    self, ProcessListAction, ProcessListViewVm, ProcessResult, PROCESS_COLUMN_NAMES,
};
use crate::views::server_status_view::{
    self, ServerStatusAction, ServerStatusVm, StatusValue, StatusVariableVm, TrendPointVm,
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonitorKind {
    Processes,
    Status,
}

impl MonitorKind {
    pub(crate) fn supported(self, attachment: &Attachment) -> bool {
        match self {
            Self::Processes => attachment.process_list,
            Self::Status => attachment.server_status,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Processes => "common.processList",
            Self::Status => "serverStatus.dashboardTitle",
        }
    }
}

#[derive(Default)]
pub(crate) struct NativeMonitor {
    tabs: BTreeMap<u32, Panel>,
    confirm: ConfirmDialogState,
    termination: Option<Termination>,
}

struct Panel {
    owner: Attachment,
    view: PanelView,
    pending: Option<Pending>,
}

enum PanelView {
    Processes(ProcessListViewVm),
    Status(StatusPanel),
}

#[derive(Default)]
struct StatusPanel {
    vm: ServerStatusVm,
    prev: TrendPrevSample,
    history: HashMap<String, TrendSeries>,
    charts: BTreeMap<&'static str, crate::components::chart::renderers::NativeChartRenderers>,
    next_refresh: Option<f64>,
}

struct Termination {
    tab: u32,
    pid: i64,
    owner: Attachment,
}

impl PanelView {
    fn kind(&self) -> MonitorKind {
        match self {
            Self::Processes(_) => MonitorKind::Processes,
            Self::Status(_) => MonitorKind::Status,
        }
    }
}

pub(crate) fn scope(state: &AppState, connection: &str) -> Option<Attachment> {
    state
        .connection.navigator_objects
        .current(state)
        .filter(|owner| {
            owner.connection == connection && (owner.server_status || owner.process_list)
        })
        .cloned()
}

pub(crate) fn open(state: &mut AppState, owner: &Attachment, name: &str, kind: MonitorKind) {
    if scope(state, &owner.connection).as_ref() != Some(owner) || !kind.supported(owner) {
        return;
    }
    let existing = state.connection.native_monitor.tabs.iter().find_map(|(id, panel)| {
        (&panel.owner == owner && panel.view.kind() == kind).then_some(*id)
    });
    if let Some(id) = existing {
        state.select_tab(id);
        return;
    }
    let title = with_language(state.builtin_language(), || t(kind.title()).to_owned());
    let Some(id) = state.tabs.open(TabKind::Object, &title) else {
        return;
    };
    let view = match kind {
        MonitorKind::Processes => PanelView::Processes(ProcessListViewVm {
            db_session_id: owner.attachment_token.clone(),
            connection_name: name.to_owned(),
            ..Default::default()
        }),
        MonitorKind::Status => PanelView::Status(StatusPanel {
            vm: ServerStatusVm {
                db_session_id: owner.attachment_token.clone(),
                connection_name: name.to_owned(),
                auto_refresh: 5_000,
                ..Default::default()
            },
            ..Default::default()
        }),
    };
    state.connection.native_monitor.tabs.insert(
        id,
        Panel {
            owner: owner.clone(),
            view,
            pending: None,
        },
    );
    state.select_tab(id);
    load(state, id, false);
}

pub(crate) fn clear(state: &mut AppState) {
    let panels = std::mem::take(&mut state.connection.native_monitor.tabs);
    for id in panels.keys() {
        state.tabs.close(*id);
    }
    state.connection.native_monitor.confirm.pending = None;
    state.connection.native_monitor.termination = None;
}

pub(crate) fn close_tab(state: &mut AppState, id: u32) {
    state.connection.native_monitor.tabs.remove(&id);
    if state
        .connection.native_monitor
        .termination
        .as_ref()
        .is_some_and(|target| target.tab == id)
    {
        state.connection.native_monitor.confirm.pending = None;
        state.connection.native_monitor.termination = None;
    }
}

pub(crate) fn tab_connection(state: &AppState, id: u32) -> Option<&str> {
    state
        .connection.native_monitor
        .tabs
        .get(&id)
        .map(|panel| panel.owner.connection.as_str())
}

fn owned(state: &AppState, id: u32) -> bool {
    state
        .connection.native_monitor
        .tabs
        .get(&id)
        .is_some_and(|panel| state.connection.navigator_objects.current(state) == Some(&panel.owner))
}

fn selected(state: &AppState, id: u32) -> bool {
    state.active == Section::Workspace
        && state.tabs.selected().is_some_and(|tab| tab.id == id)
        && owned(state, id)
}

fn load(state: &mut AppState, id: u32, manual: bool) {
    if !owned(state, id) {
        return;
    }
    let Some(panel) = state.connection.native_monitor.tabs.get(&id) else {
        return;
    };
    if panel.pending.is_some() {
        return;
    }
    let operation = match panel.view {
        PanelView::Processes(_) => Operation::ProcessList,
        PanelView::Status(_) => Operation::ServerStatus,
    };
    let answer = begin(state, operation);
    let Some(panel) = state.connection.native_monitor.tabs.get_mut(&id) else {
        return;
    };
    match &mut panel.view {
        PanelView::Processes(vm) => {
            vm.loading = answer.is_ok();
            vm.error.clear();
        }
        PanelView::Status(panel) => {
            panel.vm.loading = answer.is_ok();
            panel.vm.button_loading = manual && answer.is_ok();
            panel.vm.error.clear();
        }
    }
    match answer {
        Ok(pending) => panel.pending = Some(pending),
        Err(error) => fail(panel, error),
    }
}

fn fail(panel: &mut Panel, error: String) {
    match &mut panel.view {
        PanelView::Processes(vm) => {
            vm.error = error;
            vm.loading = false;
            vm.killing = false;
        }
        PanelView::Status(panel) => {
            panel.vm.error = error;
            panel.vm.loading = false;
            panel.vm.button_loading = false;
            panel.vm.status = None;
        }
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(value) => value.clone(),
        value => value.to_string(),
    }
}

fn process_result(reply: Value) -> Option<ProcessResult> {
    let Value::Object(mut envelope) = reply else {
        return None;
    };
    let Value::Array(processes) = envelope.remove("processes")? else {
        return None;
    };
    let rows = processes
        .into_iter()
        .map(|process| {
            let Value::Object(mut fields) = process else {
                return vec![String::new(); PROCESS_COLUMN_NAMES.len()];
            };
            PROCESS_COLUMN_NAMES
                .into_iter()
                .map(|name| match fields.remove(name).unwrap_or(Value::Null) {
                    Value::String(value) => value,
                    Value::Null => String::new(),
                    value => value.to_string(),
                })
                .collect()
        })
        .collect();
    let columns = PROCESS_COLUMN_NAMES
        .into_iter()
        .map(str::to_owned)
        .collect();
    Some(ProcessResult { rows, columns })
}

fn apply_status(panel: &mut StatusPanel, data: Value) -> Result<(), String> {
    let Some(data) = data.as_object() else {
        return Err(t("serverStatus.invalidResponse").into());
    };
    let now = chrono::Utc::now().timestamp_millis();
    let update = update_trend_history(&TrendUpdateInput {
        record: data.clone().into_iter().collect(),
        now,
        period_ms: i64::try_from(panel.vm.auto_refresh).ok(),
        prev: std::mem::take(&mut panel.prev),
        history: std::mem::take(&mut panel.history),
        statements: data.get("statementCounters").cloned(),
    });
    panel.prev = update.prev;
    panel.history = update.history;
    panel.vm.history = panel
        .history
        .iter()
        .map(|(key, series)| {
            (
                key.clone(),
                series
                    .iter()
                    .map(|point| TrendPointVm {
                        t: point.t,
                        v: point.v,
                    })
                    .collect(),
            )
        })
        .collect();
    panel.vm.status = Some(
        data.iter()
            .map(|(key, value)| {
                let value = match value {
                    Value::Null => StatusValue::Null,
                    Value::Bool(value) => StatusValue::Bool(*value),
                    Value::Number(number) => {
                        number.as_f64().map_or(StatusValue::Null, StatusValue::Num)
                    }
                    value => StatusValue::Str(display(value)),
                };
                (key.clone(), value)
            })
            .collect(),
    );
    panel.vm.variables = data
        .get("statusVariables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(StatusVariableVm {
                name: item.get("name")?.as_str()?.to_owned(),
                value: item
                    .get("value")
                    .filter(|value| !value.is_null())
                    .map(display),
            })
        })
        .collect();
    for card in server_status_view::chart_cards(&panel.vm) {
        panel.charts.entry(card.key).or_default();
    }
    panel.vm.last_updated_at = Some(now);
    panel.vm.loading = false;
    panel.vm.button_loading = false;
    Ok(())
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    if state.connection.native_monitor.tabs.is_empty() {
        return false;
    }
    if state.connection.connect_loading.is_some() {
        return false;
    }
    let current = state.connection.navigator_objects.current(state).cloned();
    if current.is_none() || state.desktop.native_navigator_objects_attachment() != current {
        clear(state);
        return true;
    }
    let mut reload = Vec::new();
    let mut changed = false;
    let language = state.builtin_language();
    let active = state
        .tabs
        .selected()
        .filter(|_| state.active == Section::Workspace)
        .map(|tab| tab.id);
    for (id, panel) in &mut state.connection.native_monitor.tabs {
        if let Some(pending) = &panel.pending {
            if let Some(result) = receive(pending) {
                panel.pending = None;
                changed = true;
                let outcome = match (&mut panel.view, result) {
                    (PanelView::Status(status), Ok(Reply::ServerStatus(data))) => {
                        with_language(language, || apply_status(status, data))
                    }
                    (PanelView::Processes(process), Ok(Reply::ProcessList(data))) => {
                        match process_result(data) {
                            Some(result) => {
                                process.result = Some(result);
                                process.loading = false;
                                process.highlighted_row = None;
                                Ok(())
                            }
                            None => Err(with_language(language, || {
                                t("processList.loadFailed").into()
                            })),
                        }
                    }
                    (PanelView::Processes(process), Ok(Reply::ProcessTerminated)) => {
                        process.killing = false;
                        reload.push(*id);
                        Ok(())
                    }
                    (_, Err(error)) => Err(error),
                    _ => Err("The Navigator returned an unexpected reply.".into()),
                };
                if let Err(error) = outcome {
                    fail(panel, error);
                }
            } else {
                tx.wake_after(POLL_INTERVAL);
            }
        }
        if let PanelView::Status(status) = &mut panel.view {
            if active == Some(*id) && status.vm.auto_refresh > 0 {
                let seconds = status.vm.auto_refresh as f64 / 1_000.0;
                let deadline = status.next_refresh.get_or_insert(now + seconds);
                if now >= *deadline {
                    *deadline = now + seconds;
                    reload.push(*id);
                }
                tx.wake_after(Duration::from_secs_f64((*deadline - now).max(0.0)));
            } else {
                status.next_refresh = None;
            }
        }
    }
    for id in reload {
        load(state, id, false);
        tx.wake_after(POLL_INTERVAL);
        changed = true;
    }
    changed
}

fn status_action(state: &mut AppState, id: u32, action: ServerStatusAction) {
    if !selected(state, id) {
        return;
    }
    let Some(Panel {
        view: PanelView::Status(status),
        ..
    }) = state.connection.native_monitor.tabs.get_mut(&id)
    else {
        return;
    };
    match action {
        ServerStatusAction::Load { manual, .. } => load(state, id, manual),
        ServerStatusAction::Refresh { .. } => load(state, id, true),
        ServerStatusAction::SetAutoRefresh(ms) if matches!(ms, 0 | 5_000 | 10_000 | 30_000) => {
            status.vm.auto_refresh = ms;
            status.vm.auto_refresh_open = false;
            status.next_refresh = None;
        }
        ServerStatusAction::ToggleAutoRefreshOptions => {
            status.vm.auto_refresh_open = !status.vm.auto_refresh_open
        }
        ServerStatusAction::CloseAutoRefreshOptions => status.vm.auto_refresh_open = false,
        ServerStatusAction::SelectTab(tab) => status.vm.view_tab = tab,
        _ => {}
    }
}

fn process_action(state: &mut AppState, id: u32, action: ProcessListAction) {
    if !selected(state, id) {
        return;
    }
    let Some(Panel {
        view: PanelView::Processes(process),
        owner,
        pending,
    }) = state.connection.native_monitor.tabs.get_mut(&id)
    else {
        return;
    };
    match action {
        ProcessListAction::Refresh => load(state, id, true),
        ProcessListAction::SelectRow(row) => process.highlighted_row = Some(row),
        ProcessListAction::Sort(column) => {
            use rune_kit::SortDir;
            process.sort = Some(match process.sort {
                Some((current, SortDir::Ascending)) if current == column => {
                    (column, SortDir::Descending)
                }
                _ => (column, SortDir::Ascending),
            });
            process.highlighted_row = None;
        }
        ProcessListAction::KillRequest {
            pid,
            db_session_id,
            title,
            message,
            confirm_label,
        } if pid > 0
            && owner.terminate_process
            && owner.attachment_token == db_session_id
            && pending.is_none()
            && process.highlighted_pid() == Some(pid) =>
        {
            let owner = owner.clone();
            state.connection.native_monitor.confirm.open(ConfirmOptionsVm {
                title,
                message,
                confirm_label: Some(confirm_label),
                kind: ConfirmKind::Warning,
                ..Default::default()
            });
            state.connection.native_monitor.termination = Some(Termination {
                tab: id,
                pid,
                owner,
            });
        }
        _ => {}
    }
}

fn answer_termination(state: &mut AppState, request_id: u64, accepted: bool) {
    if state
        .connection.native_monitor
        .confirm
        .answer(request_id, accepted)
        .is_none()
    {
        return;
    }
    let Some(target) = state.connection.native_monitor.termination.take() else {
        return;
    };
    if !accepted || !selected(state, target.tab)
        || !state.connection.native_monitor.tabs.get(&target.tab).is_some_and(|panel| {
            panel.owner == target.owner && panel.pending.is_none()
                && matches!(&panel.view, PanelView::Processes(vm) if vm.highlighted_pid() == Some(target.pid))
        })
    {
        return;
    }
    let result = begin(state, Operation::TerminateProcess { pid: target.pid });
    let Some(panel) = state.connection.native_monitor.tabs.get_mut(&target.tab) else {
        return;
    };
    match result {
        Ok(pending) => {
            panel.pending = Some(pending);
            if let PanelView::Processes(vm) = &mut panel.view {
                vm.killing = true;
            }
        }
        Err(error) => fail(panel, error),
    }
}

pub(crate) fn confirmation_active(state: &AppState) -> bool {
    state.connection.native_monitor.confirm.is_open()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let id = state.connection.native_monitor.confirm.pending_id;
    ConfirmDialogHost::new(&state.connection.native_monitor.confirm)
        .settings_warning_style()
        .on_resolved_tx(move |state, result, tx| {
            answer_termination(state, id, result);
            let target = if result {
                "process-list-refresh"
            } else {
                "process-list-kill"
            };
            tx.return_focus(target, tx.by_keys() || tx.focus_visible());
        })
        .build(dark, layer);
}

pub(crate) fn view(state: &AppState, dark: bool) -> Option<El> {
    let id = state.tabs.selected()?.id;
    if !selected(state, id) {
        return None;
    }
    let panel = state.connection.native_monitor.tabs.get(&id)?;
    Some(match &panel.view {
        PanelView::Processes(process) => process_list_view::build_live(
            process,
            Some(Rc::new(move |state, action| {
                process_action(state, id, action)
            })),
            panel.owner.terminate_process,
            dark,
        ),
        PanelView::Status(status) => server_status_view::build_with_charts(
            &status.vm,
            Some(Rc::new(move |state, action| {
                status_action(state, id, action)
            })),
            &status.charts,
            dark,
        ),
    })
}

pub(crate) fn tab_icon(state: &AppState, id: u32) -> Option<El> {
    let (glyph, color) = match state.connection.native_monitor.tabs.get(&id)?.view.kind() {
        MonitorKind::Processes => (&crate::icons::ICON_CONNECTIONS, "#fb7185"),
        MonitorKind::Status => (&crate::icons::ICON_ACTIVITY, "#34d399"),
    };
    Some(
        rune::icon(glyph, 14.0)
            .color(rune::color::hex(color)?)
            .a11y_hidden(),
    )
}

#[cfg(test)]
#[path = "native_monitor/tests.rs"]
mod tests;
