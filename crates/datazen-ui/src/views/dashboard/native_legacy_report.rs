//! Presentation for the guarded, explicitly requested native legacy report.
use crate::i18n::t;
use datazen_ui_api::native_legacy_dashboard_report::{ReportNumber, ReportRow};
use rune::{col, row, text, El, ScrollSpec};
use rune_kit::Kit;

fn number(value: &ReportNumber) -> Option<(f64, String)> {
    match value {
        ReportNumber::Integer(value) => Some((*value as f64, value.to_string())),
        ReportNumber::Real(value) if value.is_finite() => Some((*value, value.to_string())),
        ReportNumber::Real(_) => None,
    }
}

fn notice(key: String, message: &str, error: bool, k: &Kit) -> El {
    text(t(message))
        .key(key)
        .role("status")
        .w_full()
        .px(8.0)
        .py(6.0)
        .wrap()
        .font(k.ty.text_xsmall)
        .color(if error { k.c.danger.fg } else { k.c.text_muted })
}

pub(super) fn report_rows(key: &str, rows: &[ReportRow], k: &Kit) -> El {
    if rows.is_empty() {
        return notice(
            format!("{key}-empty"),
            "dashboard.workflowProjectionOutputEmpty",
            false,
            k,
        );
    }
    let Some(values) = rows
        .iter()
        .map(|row| number(&row.value))
        .collect::<Option<Vec<_>>>()
    else {
        return notice(
            format!("{key}-invalid"),
            "dashboard.nativeQueryRefreshFailed",
            true,
            k,
        );
    };
    let magnitude = values.iter().map(|(v, _)| v.abs()).fold(0.0_f64, f64::max);
    let mut list = col()
        .key(format!("{key}-rows"))
        .role("list")
        .w_full()
        .gap(6.0);
    for (index, (row_data, (amount, display))) in rows.iter().zip(values).enumerate() {
        let row_key = format!("{key}-row-{index}");
        let track_key = format!("{row_key}-track");
        let track_width = rune::memo::layout_with(&track_key, |rect| rect[2])
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(80.0);
        let half = (track_width - 1.0).max(0.0) / 2.0;
        let length = if magnitude > 0.0 {
            (amount.abs() / magnitude) as f32 * half
        } else {
            0.0
        };
        let direction = if amount < 0.0 {
            "negative"
        } else if amount > 0.0 {
            "positive"
        } else {
            "zero"
        };
        let bar = |tone, width| {
            row()
                .w(width)
                .h(10.0)
                .shrink()
                .key(format!("{row_key}-{direction}"))
                .fill(tone)
                .a11y_hidden()
        };
        let mut track = row()
            .key(track_key)
            .w_full()
            .min_w(0.0)
            .h(12.0)
            .center_y()
            .a11y_hidden();
        if amount < 0.0 {
            track = track
                .child(row().w((half - length).max(0.0)).shrink())
                .child(bar(k.c.danger.fg, length));
        } else {
            track = track.child(row().w(half).shrink());
        }
        track = track.child(
            row()
                .key(format!("{row_key}-zero-axis"))
                .w(1.0)
                .h(12.0)
                .shrink()
                .fill(if amount == 0.0 {
                    k.c.text_muted
                } else {
                    k.c.border_base
                }),
        );
        if amount > 0.0 {
            track = track.child(bar(k.c.bg_accent, length));
        }
        list = list.child(
            col()
                .key(row_key.clone())
                .role("listitem")
                .w_full()
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            text(row_data.label.clone())
                                .key(format!("{row_key}-label"))
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap()
                                .font(k.ty.text_xsmall)
                                .color(k.c.text_base)
                                .selectable(true),
                        )
                        .child(
                            text(display)
                                .key(format!("{row_key}-value"))
                                .shrink()
                                .font(k.ty.text_xsmall_medium)
                                .color(k.c.text_base)
                                .selectable(true),
                        ),
                )
                .child(track),
        );
    }
    col()
        .key(key.to_owned())
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(list)
}

use crate::{state_def::AppState, types::Section};
use datazen_ui_api::{
    native_legacy_dashboard_report::{RunError, RunRequest},
    AdapterJob, NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune_kit::{Button, ButtonVariant};
use std::collections::BTreeMap;

type Key = (String, String);
type ResultRows = Result<Vec<ReportRow>, RunError>;

#[derive(Default)]
pub(crate) struct LegacyReportRuns {
    generation: u64,
    runs: BTreeMap<Key, (RunRequest, Option<ResultRows>)>,
}

impl LegacyReportRuns {
    pub(crate) fn retire(&mut self) {
        self.runs.clear();
    }
}

fn key(request: &RunRequest) -> Key {
    (request.board_id.clone(), request.widget_id.clone())
}

fn matches(a: &RunRequest, b: &RunRequest) -> bool {
    a.board_id == b.board_id
        && a.widget_id == b.widget_id
        && a.workflow_id == b.workflow_id
        && a.generation == b.generation
}

fn current_selected(state: &AppState, request: &RunRequest) -> bool {
    if state.active != Section::Dashboards
        || state.dashboard_report_open
        || !state.desktop.supports_native_legacy_dashboard_report()
    {
        return false;
    }
    let Ok(boards) = state.desktop.list_native_dashboard_boards() else {
        return false;
    };
    let selection = &state.native_dashboard_selection;
    if selection
        .board
        .as_deref()
        .or_else(|| boards.first().map(|board| board.id.as_str()))
        != Some(request.board_id.as_str())
        || boards
            .iter()
            .filter(|board| board.id == request.board_id)
            .count()
            != 1
    {
        return false;
    }
    let Ok(Some(board)) = state.desktop.read_native_dashboard(&request.board_id) else {
        return false;
    };
    if board.board.id != request.board_id {
        return false;
    }
    let mut rows = board
        .widgets
        .iter()
        .filter(|row| row.id == request.widget_id);
    rows.next().is_some_and(|row| {
        row.workflow_id == request.workflow_id
            && row.captured_run_id.is_none()
            && matches!(
                row.source,
                NativeDashboardWidgetSource::LegacyDefaultChart { .. }
            )
    }) && rows.next().is_none()
}

fn start(state: &mut AppState, mut request: RunRequest) {
    if !current_selected(state, &request)
        || !state.native_dashboard_selection.admits_query_history()
    {
        return;
    }
    let Some(generation) = state.native_legacy_report_runs.generation.checked_add(1) else {
        return;
    };
    request.generation = generation;
    let key = key(&request);
    if state
        .native_legacy_report_runs
        .runs
        .get(&key)
        .is_some_and(|(_, result)| result.is_none())
    {
        return;
    }
    state.native_legacy_report_runs.generation = generation;
    let accepted = state
        .desktop
        .native_legacy_dashboard_report_available(&request)
        && state
            .desktop
            .begin_job(AdapterJob::RunNativeLegacyDashboardReport(request.clone()));
    state.native_legacy_report_runs.runs.insert(
        key,
        (
            request,
            if accepted {
                None
            } else {
                Some(Err(RunError::Unavailable))
            },
        ),
    );
}

pub(crate) fn deliver(state: &mut AppState, request: RunRequest, result: ResultRows) {
    if !current_selected(state, &request) {
        return;
    }
    if let Some((pending, slot)) = state.native_legacy_report_runs.runs.get_mut(&key(&request)) {
        if slot.is_none() && matches(pending, &request) {
            *slot = Some(result);
        }
    }
}

pub(crate) fn view(
    state: &AppState,
    board: &str,
    exact: &NativeDashboardWidgetIdentity,
    native_id: u64,
    k: &Kit,
) -> (El, El) {
    let request = RunRequest {
        board_id: board.to_owned(),
        widget_id: exact.id.clone(),
        workflow_id: exact.workflow_id.clone(),
        generation: 0,
    };
    let id = format!("dashboard-legacy-run-{native_id}");
    let entry = state
        .native_legacy_report_runs
        .runs
        .get(&key(&request))
        .filter(|(pending, _)| pending.workflow_id == request.workflow_id);
    let pending = entry.is_some_and(|(_, slot)| slot.is_none());
    let available = state
        .desktop
        .native_legacy_dashboard_report_available(&request);
    let rename = (available && !pending)
        .then(|| {
            super::native_widget_edit::button(
                state,
                board,
                exact,
                datazen_ui_api::native_dashboard_widget_edit::Source::LegacyReport,
                k,
            )
        })
        .flatten();
    let run = Button::new(t("dashboard.legacyReportRun"))
        .variant(ButtonVariant::Ghost)
        .disabled(!available || pending)
        .on_press(move |state: &mut AppState| start(state, request.clone()))
        .build(k)
        .key(id.clone());
    let result = match entry {
        Some((_, Some(Ok(rows)))) if available => report_rows(&format!("{id}-output"), rows, k),
        Some((_, Some(Err(error)))) => {
            let key = match error {
                RunError::Unavailable => "dashboard.legacyReportUnavailable",
                RunError::Busy => "dashboard.legacyReportBusy",
                RunError::IdentityChanged => "dashboard.legacyReportSourceChanged",
                RunError::SourceNeedsInitialization => {
                    "dashboard.legacyReportSourceNeedsInitialization"
                }
                RunError::ReadFailed => "dashboard.nativeQueryRefreshFailed",
            };
            notice(format!("{id}-error"), key, true, k)
        }
        Some((_, None)) if available => notice(
            format!("{id}-running"),
            "dashboard.legacyReportBusy",
            false,
            k,
        ),
        _ if !available => notice(
            format!("{id}-unavailable"),
            "dashboard.legacyReportUnavailable",
            false,
            k,
        ),
        _ => notice(format!("{id}-idle"), "dashboard.legacyReportIdle", false, k),
    };
    (row().gap(6.0).child(run).children(rename), result)
}
