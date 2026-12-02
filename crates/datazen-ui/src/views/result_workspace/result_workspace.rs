//! Port of `windows/connection/result-workspace/ResultWorkspace.tsx`.
//!
//! React is a controlled shell over one statement result: an error branch
//! (copyable error), an empty branch (`sqlFile.noResults`), or a toolbar that
//! switches between a table view and a chart view of the *same* result. View
//! resolution (`resultWorkspaceHelpers.ts`) decides which view can actually be
//! rendered without changing caller state. This port keeps that shape and
//! routes every interaction through an injected [`ResultWorkspaceAction`] host
//! port — no fake IPC, clipboard write or command.
//!
//! ## Keys
//!
//! React `tid(...)` values are kept verbatim: `result-workspace`,
//! `result-workspace-error`, `result-workspace-empty`,
//! `result-workspace-view-table` and `result-workspace-view-chart`. The table /
//! chart / summary / find-bar areas are honest keyed slots the host fills with
//! the already-ported child views.
//!
use std::rc::Rc;

use rune::{col, icon, row, text, El};

use crate::i18n::t;
use crate::icons::{ICON_BAR_CHART_3, ICON_TABLE_2};
use crate::ui::copyable::CopyableError;
use crate::ui::kit::kit;

pub const ROOT_KEY: &str = "result-workspace";
pub const ERROR_KEY: &str = "result-workspace-error";
pub const EMPTY_KEY: &str = "result-workspace-empty";
pub const VIEW_TABLE_KEY: &str = "result-workspace-view-table";
pub const VIEW_CHART_KEY: &str = "result-workspace-view-chart";
pub const TABLE_SLOT_KEY: &str = "result-workspace-table-slot";
pub const CHART_SLOT_KEY: &str = "result-workspace-chart-slot";
pub const SUMMARY_SLOT_KEY: &str = "result-workspace-summary-slot";
pub const FIND_SLOT_KEY: &str = "result-workspace-find-slot";

/// React `ResultWorkspaceView`.
#[allow(dead_code)] // contract mirror; remove when the host owns the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultWorkspaceView {
    #[default]
    Table,
    Chart,
}

/// React `ResultWorkspaceFallbackReason`.
#[allow(dead_code)] // contract mirror; remove when the shared helper lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FallbackReason {
    EmptyResult,
    NotChartable,
}

/// React `ResultWorkspaceViewResolution`.
#[allow(dead_code)] // pure result; remove when the shared helper lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewResolution {
    pub view: ResultWorkspaceView,
    pub chart_available: bool,
    pub fallback_reason: Option<FallbackReason>,
}

/// The result fields the workspace reads (columns carry a data type; rows are
/// sample strings used for numeric inference).
#[allow(dead_code)] // VM mirror; remove when the host owns the result feed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceResultVm {
    pub columns: Vec<(String, String)>,
    pub rows: Vec<Vec<String>>,
}

/// React `ResultWorkspaceProps` reduced to the observable state.
#[allow(dead_code)] // VM surface; remove when the host wires the workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultWorkspaceVm {
    pub result: Option<WorkspaceResultVm>,
    pub view: ResultWorkspaceView,
    /// Whether a saved chart config exists (ChartView can initialize without).
    pub has_chart_config: bool,
    pub error: String,
    pub row_detail_index: Option<usize>,
}

/// Field types React infers for chartability. Only numeric matters here.
#[allow(dead_code)] // pure helper; remove when fieldInference lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InferredType {
    Numeric,
    Other,
}

fn contains_ignore_ascii(haystack: &str, needles: &[&str]) -> bool {
    let lower = haystack.to_ascii_lowercase();
    needles.iter().any(|needle| lower.contains(needle))
}

fn numeric_like(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.parse::<f64>().is_ok()
}

/// React `inferFieldType` reduced to the numeric decision.
fn infer_numeric(data_type: &str, samples: &[String]) -> InferredType {
    if contains_ignore_ascii(data_type, &["bool"]) {
        return InferredType::Other;
    }
    if contains_ignore_ascii(
        data_type,
        &["int", "serial", "double", "numeric", "decimal", "real", "float", "money", "bigint", "smallint"],
    ) {
        return InferredType::Numeric;
    }
    if contains_ignore_ascii(data_type, &["timestamp", "date", "time"]) {
        return InferredType::Other;
    }
    if !samples.is_empty() && samples.iter().all(|value| numeric_like(value)) {
        return InferredType::Numeric;
    }
    InferredType::Other
}

/// React `isChartableResult`.
#[allow(dead_code)] // pure helper; remove when fieldInference lands.
pub fn is_chartable_result(result: Option<&WorkspaceResultVm>) -> bool {
    let Some(result) = result else {
        return false;
    };
    if result.rows.is_empty() || result.columns.is_empty() {
        return false;
    }
    result.columns.iter().enumerate().any(|(index, (_name, data_type))| {
        let sample_size = result.rows.len().min(50);
        let samples: Vec<String> = result
            .rows
            .iter()
            .take(sample_size)
            .filter_map(|row| row.get(index).cloned())
            .collect();
        infer_numeric(data_type, &samples) == InferredType::Numeric
    })
}

/// React `canRenderResultChart`.
#[allow(dead_code)] // pure helper; remove when the shared helper lands.
pub fn can_render_result_chart(result: Option<&WorkspaceResultVm>) -> bool {
    is_chartable_result(result)
}

/// React `resolveResultWorkspaceView`, byte-for-byte logic.
#[allow(dead_code)] // pure helper; remove when the shared helper lands.
pub fn resolve_view(vm: &ResultWorkspaceVm) -> ViewResolution {
    let chart_available = can_render_result_chart(vm.result.as_ref());
    if vm.view == ResultWorkspaceView::Table {
        return ViewResolution {
            view: ResultWorkspaceView::Table,
            chart_available,
            fallback_reason: None,
        };
    }
    let empty = vm
        .result
        .as_ref()
        .map_or(true, |result| result.rows.is_empty() || result.columns.is_empty());
    if empty {
        return ViewResolution {
            view: ResultWorkspaceView::Table,
            chart_available,
            fallback_reason: Some(FallbackReason::EmptyResult),
        };
    }
    if !chart_available {
        return ViewResolution {
            view: ResultWorkspaceView::Table,
            chart_available,
            fallback_reason: Some(FallbackReason::NotChartable),
        };
    }
    ViewResolution {
        view: ResultWorkspaceView::Chart,
        chart_available,
        fallback_reason: None,
    }
}

/// React's chart data-point handler: switch to table *before* forwarding the
/// row. The host applies these two actions in this exact order.
#[allow(dead_code)] // pure helper; remove when the host wires the chart slot.
pub fn chart_data_point_actions(row: usize) -> [ResultWorkspaceAction; 2] {
    [
        ResultWorkspaceAction::SetView(ResultWorkspaceView::Table),
        ResultWorkspaceAction::RowDetail(row),
    ]
}

/// The interactions the shell emits.
#[allow(dead_code)] // host port; remove when the host wires the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultWorkspaceAction {
    SetView(ResultWorkspaceView),
    RowDetail(usize),
    ChartConfigChange,
    /// Switch to table then forward the row (React's chart data-point order).
    ChartDataPoint(usize),
}

#[allow(dead_code)] // host port; remove when the host wires the workspace.
pub type ResultWorkspaceActionFn<S> = Rc<dyn Fn(&mut S, ResultWorkspaceAction) + 'static>;

fn view_button<S: 'static>(
    key: &str,
    label: &str,
    active: bool,
    disabled: bool,
    help: Option<&str>,
    on_action: &Option<ResultWorkspaceActionFn<S>>,
    view: ResultWorkspaceView,
    dark: bool,
) -> El {
    let k = kit(dark);
    let ink = if active { k.c.text_accent } else { k.c.text_muted };
    let mut button = row()
        .key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .checked(active)
        .focus_selected(active)
        .disabled(disabled)
        .h(20.0)
        .px(8.0)
        .gap(4.0)
        .radius(4.0)
        .center_y()
        .child(icon(if view == ResultWorkspaceView::Table { &ICON_TABLE_2 } else { &ICON_BAR_CHART_3 }, 12.0)
            .color(ink).a11y_hidden())
        .child(text(label.to_owned()).font(rune::TextStyle::new(12.0, if active { 500.0 } else { 400.0 }))
            .color(ink).a11y_hidden());
    if active {
        button = button.fill(k.alpha(k.c.bg_accent, 0.2));
    } else if disabled {
        button = button.opacity(0.4);
    } else {
        button = button.hover(k.c.surface_raised);
    }
    if let Some(help) = help {
        button = button.help(help.to_owned());
    }
    if !disabled {
        if let Some(callback) = on_action.clone() {
            let keyboard = callback.clone();
            button = crate::ui::dialog::focused_enter(
                button.focusable(true).on_press(move |s: &mut S| callback(s, ResultWorkspaceAction::SetView(view))),
                key.to_owned(),
                move |s, _| keyboard(s, ResultWorkspaceAction::SetView(view)),
            );
        }
    }
    button
}

/// Build the workspace into `layer`.
#[allow(dead_code)] // view entry; remove when the host wires the workspace.
pub fn build<S: 'static>(
    vm: &ResultWorkspaceVm,
    on_action: &Option<ResultWorkspaceActionFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);
    if !vm.error.is_empty() {
        layer.push(
            CopyableError::new(ERROR_KEY, vm.error.clone())
                .copy_button(true)
                .build::<S>(k)
                .w_full()
                .h_full()
                .center()
                .padding(16.0),
        );
        return;
    }
    if vm.result.is_none() {
        layer.push(
            col()
                .key(EMPTY_KEY)
                .role("status")
                .w_full()
                .h_full()
                .center()
                .child(
                    text(t("sqlFile.noResults"))
                        .key("result-workspace-empty-text")
                        .font(k.ty.text_small)
                        .color(k.c.text_muted),
                ),
        );
        return;
    }

    let resolution = resolve_view(vm);
    let rows_empty = vm.result.as_ref().is_none_or(|result| result.rows.is_empty());
    layer.push(mount(resolution, rows_empty, on_action, None,
        col().child(row().key(SUMMARY_SLOT_KEY).h(0.0).a11y_hidden())
            .child(row().key(FIND_SLOT_KEY).h(0.0).a11y_hidden()), dark).h_full());
}

/// Mount the controlled shell around the real table or chart.
pub(crate) fn mount<S: 'static>(
    resolution: ViewResolution,
    rows_empty: bool,
    on_action: &Option<ResultWorkspaceActionFn<S>>,
    header_actions: Option<El>,
    body: El,
    dark: bool,
) -> El {
    let k = kit(dark);
    let chart_help = if !resolution.chart_available {
        Some(if rows_empty {
            t("chart.emptyResultTooltip")
        } else {
            t("chart.notChartableTooltip")
        })
    } else {
        None
    };
    let switcher = row()
        .center_y()
        .px(2.0)
        .gap(2.0)
        .radius(6.0)
        .fill(k.c.page)
        .child(view_button::<S>(
            VIEW_TABLE_KEY,
            t("chart.viewTable"),
            resolution.view == ResultWorkspaceView::Table,
            false,
            None,
            on_action,
            ResultWorkspaceView::Table,
            dark,
        ))
        .child(view_button::<S>(
            VIEW_CHART_KEY,
            t("chart.viewChart"),
            resolution.view == ResultWorkspaceView::Chart,
            !resolution.chart_available,
            chart_help,
            on_action,
            ResultWorkspaceView::Chart,
            dark,
        ));
    let toolbar = row()
        .key("result-workspace-toolbar")
        .w_full()
        .h(33.0)
        .min_w(0.0)
        .center_y()
        .px(8.0)
        .shrink()
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(switcher)
        .children(header_actions.map(|actions| row().grow(1.0).min_w(0.0)
            .justify_end().center_y().child(actions)));

    let content = if resolution.view == ResultWorkspaceView::Table {
        col()
            .key(TABLE_SLOT_KEY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
    } else {
        col()
            .key(CHART_SLOT_KEY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
    };
    col()
        .key(ROOT_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .child(toolbar)
        .child(content.child(body))
}
