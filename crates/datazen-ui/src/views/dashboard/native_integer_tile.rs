//! Explicit stock table actions. The only automatic follow-up is a read of
//! a published or explicitly selected history result, never a Run.
use super::{
    chart_widget_tile::{ChartWidgetVm, TileViewMode},
    run_history_drawer::{RunHistoryDrawer, RunHistoryDrawerState, RunIndexEntryVm},
};
use crate::{i18n::t, state_def::AppState, types::Section};
use datazen_ui_api::{
    native_dashboard_integer_table::{
        Action, DisplayLease, IntegerTable, Outcome, ReportScalar, ScalarTable, Target,
    },
    NativeDashboardWidgetIdentity as Widget, NativeDashboardWidgetSource as Source,
};
use rune::{col, row, text, El, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

#[derive(Default)]
pub(super) struct IntegerState {
    pub(super) drawer: RunHistoryDrawerState,
    next_check: f64,
    lease: Option<DisplayLease>,
    owner: Option<Target>,
    pending: Option<Action>,
    latest: Option<DisplayTable>,
    detail: Option<DisplayTable>,
    failed: bool,
}
impl IntegerState {
    pub(super) fn reset(&mut self, desktop: &mut dyn datazen_ui_api::DesktopAdapter) {
        if let (Some(owner), Some(lease)) = (&self.owner, &self.lease) {
            desktop.release_native_dashboard_integer_display(owner, lease);
        }
        let epoch = self.drawer.index_epoch.saturating_add(1);
        *self = Self::default();
        self.drawer.index_epoch = epoch;
    }
}
fn target(board: &str, w: &Widget) -> Target {
    Target {
        board: board.into(),
        widget: w.id.clone(),
        workflow: w.workflow_id.clone(),
    }
}
fn is_chart(w: &Widget) -> bool {
    w.source == Source::IdleSqlChart
}
fn stock(w: &Widget) -> bool {
    matches!(w.source, Source::IdleSqlTable | Source::IdleSqlChart)
}
fn vm(w: &Widget) -> ChartWidgetVm {
    ChartWidgetVm {
        id: w.id.clone(),
        title: w.title.clone(),
        view_mode: if is_chart(w) {
            TileViewMode::Chart
        } else {
            TileViewMode::Table
        },
        chart_config: None,
        enabled: true,
    }
}
// A display projection only. Never infer schema, chart configuration or SQL
// from retained values. Convert once per accepted reply (not per frame).
pub(super) struct DisplayTable {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<serde_json::Value>>,
    pub(super) integer_only: bool,
}
impl DisplayTable {
    fn from_detail(reply: Outcome) -> Option<Self> {
        use serde_json::{Number, Value};
        let table = match reply {
            Outcome::Detail(IntegerTable { columns, rows }) => Self {
                columns,
                rows: rows
                    .into_iter()
                    .map(|r| r.into_iter().map(Value::from).collect())
                    .collect(),
                integer_only: true,
            },
            Outcome::ScalarDetail(ScalarTable { columns, rows }) => Self {
                columns,
                rows: rows
                    .into_iter()
                    .map(|r| {
                        r.into_iter()
                            .map(|v| {
                                Some(match v {
                                    ReportScalar::Null => Value::Null,
                                    ReportScalar::Integer(n) => Value::from(n),
                                    ReportScalar::Real(n) => Value::Number(Number::from_f64(n)?),
                                    ReportScalar::Text(s) => Value::String(s),
                                })
                            })
                            .collect::<Option<Vec<_>>>()
                    })
                    .collect::<Option<Vec<_>>>()?,
                integer_only: false,
            },
            _ => return None,
        };
        (!table.columns.is_empty() && table.rows.iter().all(|r| r.len() == table.columns.len()))
            .then_some(table)
    }
}

impl AppState {
    fn integer_owner(&self, target: &Target) -> Option<Widget> {
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !self.desktop.supports_native_dashboard_integer_table(target)
        {
            return None;
        }
        let boards = self.desktop.list_native_dashboard_boards().ok()?;
        if boards.iter().filter(|b| b.id == target.board).count() != 1
            || self
                .native_dashboard_selection
                .board
                .as_deref()
                .or_else(|| boards.first().map(|b| b.id.as_str()))
                != Some(&target.board)
        {
            return None;
        }
        let board = self.desktop.read_native_dashboard(&target.board).ok()??;
        if board.board.id != target.board {
            return None;
        }
        let mut rows = board.widgets.into_iter().filter(|w| w.id == target.widget);
        let w = rows.next()?;
        (rows.next().is_none()
            && w.captured_run_id.is_none()
            && stock(&w)
            && w.workflow_id == target.workflow)
            .then_some(w)
    }
    fn integer_begin(&mut self, target: &Target, action: Action) {
        let Some(w) = self.integer_owner(target) else {
            return;
        };
        if !self.native_dashboard_selection.admits_query_history() {
            return;
        }
        let ui = &mut self.native_dashboard_selection.integer;
        if ui.pending.is_some() {
            return;
        }
        if ui.owner.as_ref() != Some(target) {
            ui.reset(self.desktop.as_mut());
            ui.owner = Some(target.clone())
        }
        ui.failed = false;
        ui.latest = None;
        ui.detail = None;
        ui.lease = None;
        if !self
            .desktop
            .begin_native_dashboard_integer_table(target, action.clone())
        {
            ui.failed = true;
            return;
        }
        if action == Action::History {
            ui.detail = None;
            ui.drawer.begin_resync(&target.board, &vm(&w))
        }
        ui.pending = Some(action);
    }
    fn integer_detail(&mut self, target: &Target, id: String, select: bool) {
        if self.integer_owner(target).is_none() {
            return;
        }
        let ui = &mut self.native_dashboard_selection.integer;
        if ui.owner.as_ref() != Some(target)
            || ui.pending.is_some()
            || !ui.drawer.open
            || !ui.drawer.index.iter().any(|e| e.id == id)
            || !ui.lease.as_ref().is_some_and(|l| {
                self.desktop
                    .native_dashboard_integer_table_display_current(target, l)
            })
        {
            return;
        }
        if select && !ui.drawer.select(&id) {
            return;
        }
        ui.detail = None;
        ui.lease = None;
        let action = Action::Detail(id);
        if self
            .desktop
            .begin_native_dashboard_integer_table(target, action.clone())
        {
            ui.pending = Some(action)
        } else {
            ui.drawer.deliver_run_error(
                t("dashboard.nativeCatalogError").into(),
                ui.drawer.run_epoch,
            );
        }
    }
    pub(crate) fn poll_integer_tile(&mut self, now: f64, tx: &mut Tx) -> bool {
        let answer = self.desktop.poll_native_dashboard_integer_table();
        // Take the terminal observation immediately, even if the view closed
        // while the worker was busy. An abandoned reply must drop its watch.
        let terminal = answer.as_ref().and_then(|(target, _, _)| {
            self.desktop
                .native_dashboard_integer_table_display_lease(target)
                .map(|lease| (target.clone(), lease))
        });
        let discard = |desktop: &mut dyn datazen_ui_api::DesktopAdapter| {
            if let Some((t, l)) = &terminal {
                desktop.release_native_dashboard_integer_display(t, l)
            }
        };
        let Some(owner) = self.native_dashboard_selection.integer.owner.clone() else {
            discard(self.desktop.as_mut());
            return false;
        };
        let state = &self.native_dashboard_selection.integer;
        if answer.is_none() && self.active == Section::Dashboards && !self.dashboard_report_open {
            if state.pending.is_some() {
                tx.wake_after(std::time::Duration::from_millis(40));
                return false;
            }
            if state.lease.is_none() || now < state.next_check {
                return false;
            }
        }
        if self.integer_owner(&owner).is_none() {
            discard(self.desktop.as_mut());
            self.native_dashboard_selection
                .integer
                .reset(self.desktop.as_mut());
            return true;
        }
        let ui = &mut self.native_dashboard_selection.integer;
        let Some((target, action, mut outcome)) = answer else {
            if ui.lease.as_ref().is_some_and(|l| {
                !self
                    .desktop
                    .native_dashboard_integer_table_display_current(&owner, l)
            }) {
                ui.reset(self.desktop.as_mut());
                ui.owner = Some(owner);
                ui.failed = true;
                return true;
            }
            if ui.lease.is_some() {
                ui.next_check = now + 0.5;
                tx.wake_after(std::time::Duration::from_millis(500));
            }
            return false;
        };
        if target != owner || ui.pending.as_ref() != Some(&action) {
            discard(self.desktop.as_mut());
            return false;
        }
        ui.pending = None;
        if outcome != Outcome::Unavailable {
            ui.lease = terminal.as_ref().map(|(_, l)| l.clone()).filter(|l| {
                self.desktop
                    .native_dashboard_integer_table_display_current(&owner, l)
            });
            if ui.lease.is_none() {
                discard(self.desktop.as_mut());
                outcome = Outcome::Unavailable
            }
        }
        match (action, outcome) {
            (Action::Run, Outcome::Published(id)) => {
                ui.lease = None;
                let read = Action::Detail(id);
                if self
                    .desktop
                    .begin_native_dashboard_integer_table(&owner, read.clone())
                {
                    ui.pending = Some(read)
                } else {
                    ui.failed = true
                }
            }
            (Action::History, Outcome::History(rows)) if ui.drawer.open => {
                let entries = rows
                    .into_iter()
                    .map(|r| {
                        let ms = i64::try_from(r.completed_at_ms).ok()?;
                        let stamp = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)?
                            .to_rfc3339();
                        Some(RunIndexEntryVm::from_wire(
                            &r.execution,
                            &stamp,
                            "ok",
                            false,
                        ))
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(entries) = entries {
                    ui.drawer.deliver_index(entries, ui.drawer.index_epoch);
                    if let Some(id) = ui.drawer.selected_id.clone() {
                        self.integer_detail(&owner, id, false)
                    }
                } else {
                    ui.drawer.deliver_index_error(
                        t("dashboard.nativeCatalogError").into(),
                        ui.drawer.index_epoch,
                    );
                }
            }
            (Action::Detail(id), detail @ (Outcome::Detail(_) | Outcome::ScalarDetail(_))) => {
                if let Some(data) = DisplayTable::from_detail(detail) {
                    if ui.drawer.open && ui.drawer.selected_id.as_ref() == Some(&id) {
                        ui.drawer.loading_run = false;
                        ui.detail = Some(data)
                    } else if !ui.drawer.open {
                        ui.latest = Some(data)
                    }
                } else {
                    ui.failed = true;
                    if ui.drawer.open {
                        ui.drawer.deliver_run_error(
                            t("dashboard.nativeCatalogError").into(),
                            ui.drawer.run_epoch,
                        );
                    }
                }
            }
            (Action::History, _) if ui.drawer.open => {
                ui.drawer.deliver_index_error(
                    t("dashboard.nativeCatalogError").into(),
                    ui.drawer.index_epoch,
                );
            }
            (Action::Detail(_), _) if ui.drawer.open => {
                ui.drawer.deliver_run_error(
                    t("dashboard.nativeCatalogError").into(),
                    ui.drawer.run_epoch,
                );
            }
            _ => ui.failed = true,
        }
        tx.wake_after(std::time::Duration::from_millis(40));
        true
    }
}
pub(super) fn body(state: &AppState, board: &str, w: &Widget, dark: bool, k: &Kit) -> El {
    let target = target(board, w);
    let ui = &state.native_dashboard_selection.integer;
    let mut body = col().w_full().min_w(0.0).gap(4.0);
    let current = ui.owner.as_ref() == Some(&target);
    if state
        .desktop
        .supports_native_dashboard_integer_table(&target)
    {
        let mut bar = row().w_full().gap(4.0);
        for (key, label, action) in [
            ("run", "dashboard.workflowProjectionRun", Action::Run),
            ("history", "dashboard.history", Action::History),
        ] {
            let owner = target.clone();
            bar = bar.child(
                Button::new(t(label))
                    .variant(ButtonVariant::Ghost)
                    .disabled(ui.pending.is_some())
                    .on_press(move |s: &mut AppState| s.integer_begin(&owner, action.clone()))
                    .build(k)
                    .key(format!("dashboard-integer-{}-{key}", w.id)),
            );
        }
        body = body.child(bar);
        if current {
            if ui.pending.is_some() && !ui.drawer.open {
                return body.child(text(t("common.loading")).color(k.c.text_muted));
            }
            if ui.failed {
                return body.child(text(t("dashboard.nativeCatalogError")).color(k.c.danger.fg));
            }
            if let Some(data) = &ui.latest {
                if !ui.lease.as_ref().is_some_and(|l| {
                    state
                        .desktop
                        .native_dashboard_integer_table_display_current(&target, l)
                }) {
                    return body.child(
                        text(t("dashboard.legacyReportSourceChanged")).color(k.c.danger.fg),
                    );
                }
                let config = ui.lease.as_ref().and_then(|lease| {
                    state
                        .desktop
                        .native_dashboard_integer_chart_config(&target, lease)
                });
                return body.child(if is_chart(w) {
                    chart(data, config.as_ref(), dark)
                } else {
                    super::native_selected::integer_table(data, k)
                });
            }
        }
    }
    body.child(
        text(t("dashboard.nativeWorkflowNotRun"))
            .key("dashboard-stock-table-not-run")
            .role("status")
            .w_full()
            .min_w(0.0)
            .wrap()
            .color(k.c.text_muted),
    )
}
pub(super) fn overlay(
    state: &AppState,
    board: &str,
    widgets: &[Widget],
    dark: bool,
    layer: &mut Vec<El>,
) {
    let ui = &state.native_dashboard_selection.integer;
    let Some(owner) = ui
        .owner
        .as_ref()
        .filter(|o| o.board == board && ui.drawer.open)
    else {
        return;
    };
    let Some(w) = widgets
        .iter()
        .find(|w| stock(w) && target(board, w) == *owner)
    else {
        return;
    };
    let widget = vm(w);
    let key = owner.clone();
    let pick = key.clone();
    let epoch = ui.drawer.index_epoch;
    let proof = ui.lease.as_ref().is_some_and(|l| {
        state
            .desktop
            .native_dashboard_integer_table_display_current(owner, l)
    });
    let muted;
    let drawer_state = if proof {
        &ui.drawer
    } else {
        let mut hidden = RunHistoryDrawerState::default();
        hidden.begin_resync(board, &widget);
        if ui.pending.is_none() {
            hidden.deliver_index_error(
                t("dashboard.legacyReportUnavailable").into(),
                hidden.index_epoch,
            );
        }
        muted = hidden;
        &muted
    };
    let mut drawer = RunHistoryDrawer::new(drawer_state, &widget)
        .on_close(move |s: &mut AppState| {
            let ui = &mut s.native_dashboard_selection.integer;
            if ui.owner.as_ref() == Some(&key) && ui.drawer.index_epoch == epoch {
                ui.reset(s.desktop.as_mut())
            }
        })
        .on_select(move |s: &mut AppState, id| {
            if s.native_dashboard_selection.integer.drawer.index_epoch == epoch {
                s.integer_detail(&pick, id, true)
            }
        });
    let render;
    if let Some(data) = ui.detail.as_ref().filter(|_| proof) {
        let config = ui.lease.as_ref().and_then(|lease| {
            state
                .desktop
                .native_dashboard_integer_chart_config(owner, lease)
        });
        let valid = config.is_some();
        let mode = ui.drawer.view_mode;
        render = move |k: &Kit| {
            if is_chart(w) && mode == TileViewMode::Chart {
                chart(data, config.as_ref(), dark)
            } else {
                super::native_selected::integer_table(data, k)
            }
        };
        drawer = drawer.typed_table(&render);
        if is_chart(w) && valid {
            let owner = owner.clone();
            drawer = drawer.with_typed_view_toggle().on_view_mode_change(
                move |s: &mut AppState, mode| {
                    let ui = &mut s.native_dashboard_selection.integer;
                    if ui.owner.as_ref() == Some(&owner) && ui.drawer.index_epoch == epoch {
                        ui.drawer.set_view_mode(mode);
                    }
                },
            );
        }
    }
    drawer.build(dark, layer);
}

fn chart(data: &DisplayTable, config: Option<&datazen_ui_api::ChartConfig>, dark: bool) -> El {
    use crate::components::chart::{
        chart_empty_state::{ChartEmptyReason, ChartEmptyState},
        chart_view::{ColumnInfo, StatementCell, StatementResult, MAX_CHART_ROWS},
    };
    use serde_json::Value;
    let empty = |reason| {
        col()
            .key("dashboard-stock-scalar-chart")
            .w_full()
            .h(270.0)
            .child(ChartEmptyState::new(reason).build(dark))
    };
    let Some(config) = config else {
        return empty(ChartEmptyReason::NoConfig);
    };
    let unique = |name: &str| {
        data.columns
            .iter()
            .filter(|column| column.as_str() == name)
            .count()
            == 1
    };
    if !config.x_axis.as_ref().is_some_and(|x| unique(x))
        || config.y_axes.is_empty()
        || !config.y_axes.iter().all(|y| unique(y))
        || config.group_by.as_ref().is_some_and(|g| !unique(g))
    {
        return empty(ChartEmptyReason::NoConfig);
    }
    if data.rows.is_empty() {
        return empty(ChartEmptyReason::NoData);
    }
    // Only the chart projection uses the shared floating-point renderer.
    // The exact original integer and Unicode cells remain in the table.
    let result = StatementResult {
        columns: data
            .columns
            .iter()
            .map(|name| ColumnInfo {
                name: name.clone(),
                data_type: String::new(),
            })
            .collect(),
        rows: data
            .rows
            .iter()
            .take(MAX_CHART_ROWS)
            .map(|row| {
                row.iter()
                    .map(|cell| match cell {
                        Value::Null => StatementCell::Null,
                        Value::String(s) => StatementCell::Text(s.clone()),
                        Value::Number(n) => n
                            .as_f64()
                            .map_or(StatementCell::Null, StatementCell::Number),
                        _ => StatementCell::NonScalar,
                    })
                    .collect()
            })
            .collect(),
    };
    super::query_result_chart::mount_stock_scalar(&result, config, dark)
}
