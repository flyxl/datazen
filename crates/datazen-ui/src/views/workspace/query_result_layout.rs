//! The host for the live Query Table result, shared by automatic/pinned layout.
use crate::ui::layout;
use crate::ui::typography::styled_text;
use crate::{data_grid, AppState};
use rune::{row, El};

use crate::i18n::t;

pub(super) const KEY: &str = "query-results-host";
const FRAME_KEY: &str = "result-grid";
const MIN_ESTIMATE: f32 = 140.0;
const REFERENCE_HEADER_STATUS: f32 = 70.0;
const REFERENCE_ROW: f32 = 32.0;
const REFERENCE_EMPTY: f32 = 226.0;
// One steady wide result toolbar (33) plus the actual status strip (32).
const BASE_CHROME: f32 = 65.0;
const CHART_PANE_MIN: f32 = 180.0;
const QUERY_MAIN_TOOLBAR_HEIGHT: f32 = 36.0;
const QUERY_EDITOR_SPLITTER_HEIGHT: f32 = 6.0;
pub(super) const QUERY_RUNNING_RESULT_HEIGHT: f32 = 140.0;
pub(super) const QUERY_STATE_RESULT_HEIGHT: f32 = 320.0;

pub(super) fn automatic_editor_height(result_content_height: f32) -> Option<f32> {
    rune::memo::layout_with("query-main", move |rect| {
        automatic_editor_height_for(rect[3], result_content_height)
    })
}

fn automatic_editor_height_for(query_main_height: f32, result_content_height: f32) -> f32 {
    let result_height = result_content_height.min(query_main_height * 0.5);
    (query_main_height - QUERY_MAIN_TOOLBAR_HEIGHT - QUERY_EDITOR_SPLITTER_HEIGHT - result_height)
        .max(crate::constants::QUERY_EDITOR_HEIGHT_MIN as f32)
}

pub(super) fn automatic_running_height() -> f32 {
    rune::memo::layout_with("query-main", |rect| {
        QUERY_RUNNING_RESULT_HEIGHT.min(rect[3] * 0.5)
    })
    .unwrap_or(QUERY_RUNNING_RESULT_HEIGHT)
}

pub(super) fn running_host(automatic: bool, dark: bool) -> El {
    let host = layout::full_column(KEY).min_h(QUERY_RUNNING_RESULT_HEIGHT);
    let host = if automatic {
        host.h(automatic_running_height()).shrink()
    } else {
        host.grow(1.0).min_h(QUERY_RUNNING_RESULT_HEIGHT)
    };
    host.child(
        row()
            .key("query-loading")
            .role("status")
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .child(
                crate::ui::spinner::Spinner::new("query-loading-spinner")
                    .size(crate::ui::spinner::SpinnerSize::Sm)
                    .build(dark),
            )
            .child(styled_text(
                t("query.executing"),
                crate::ui::kit::kit(dark).ty.small,
                crate::ui::kit::kit(dark).c.text_muted,
            )),
    )
}

pub(super) fn chart_host(automatic: bool, tabs: Option<El>, body: Option<El>) -> El {
    let host = layout::full_column(KEY).min_h(CHART_PANE_MIN);
    let host = if automatic {
        let height = rune::memo::layout_with("query-main", |rect| rect[3] * 0.5)
            .unwrap_or(220.0)
            .max(CHART_PANE_MIN);
        host.h(height).shrink()
    } else {
        host.grow(1.0)
    };
    host.children(tabs).children(body)
}

pub(super) fn chart_editor_max() -> Option<f32> {
    rune::memo::layout_with("query-main", |rect| {
        (rect[3] - CHART_PANE_MIN - 42.0).max(crate::constants::QUERY_EDITOR_HEIGHT_MIN as f32)
    })
}

/// Keep the same result/tab/viewport path when dragging changes the sizing
/// policy. Otherwise Rune gives the grid new identities for scroll and input.
pub(super) fn table_host(
    state: &AppState,
    grid: &data_grid::DataGrid,
    dark: bool,
    automatic: bool,
    tabs: Option<El>,
    body: Option<El>,
) -> El {
    let frame = rune::memo::layout_size(FRAME_KEY);
    // The difference includes the genuine tab strip, status, and optional
    // Find/export/truncation controls. Measure the outer sheet before gutters;
    // reading the scroll viewport here would feed scrollbar height back in.
    let chrome = rune::memo::layout_with(KEY, |rect| rect)
        .zip(rune::memo::layout_with(FRAME_KEY, |rect| rect))
        .map_or(0.0, |(host, sheet)| {
            // A small query result viewport can scroll its content while the
            // grid frame stays taller than the viewport. Measure the content
            // before the frame, and fall back to the remaining host height.
            (sheet[1] - host[1]).max(host[3] - sheet[3]).max(0.0)
        });
    let host = layout::full_column(KEY).min_h(0.0);
    let host = if automatic {
        // Match the original's cap on the results as a whole, measured
        // against the query column rather than the editor or application.
        let cap = rune::memo::layout_with("query-main", |rect| rect[3] * 0.5);
        let width = frame
            .map(|[width, _]| width)
            .or_else(|| rune::memo::layout_with("query-main", |rect| rect[2]))
            .unwrap_or(f32::INFINITY);
        let grid_height = data_grid::query_result_auto_grid_height(state, grid, dark, width);
        let viewport_floor = data_grid::query_result_viewport_floor(state, dark);
        host.h(automatic_height(
            chrome,
            grid_height,
            viewport_floor,
            grid.rows,
            cap,
        ))
        .shrink()
    } else {
        let floor =
            (chrome + data_grid::query_result_viewport_floor(state, dark)).max(MIN_ESTIMATE);
        host.grow(1.0).min_h(floor)
    };
    host.children(tabs).children(body)
}

fn automatic_height(
    chrome: f32,
    grid: f32,
    viewport_floor: f32,
    rows: u32,
    cap: Option<f32>,
) -> f32 {
    let chrome = chrome.max(BASE_CHROME);
    let reference = if rows == 0 {
        REFERENCE_EMPTY
    } else {
        (REFERENCE_HEADER_STATUS + rows as f32 * REFERENCE_ROW).max(MIN_ESTIMATE)
    };
    // Keep the full empty placeholder, or at least one complete real row.
    // Preserve the real measured extras for Find, narrow messages, and tabs.
    let essential = chrome
        + if rows == 0 {
            grid
        } else {
            viewport_floor.min(grid)
        };
    (reference + chrome - BASE_CHROME)
        .max(essential)
        .min(cap.unwrap_or(MIN_ESTIMATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_run_and_error_heights_match_the_shared_query_panel_budget() {
        assert_eq!(
            automatic_editor_height_for(544.0, QUERY_RUNNING_RESULT_HEIGHT),
            362.0
        );
        assert_eq!(
            automatic_editor_height_for(544.0, QUERY_STATE_RESULT_HEIGHT),
            230.0
        );
        assert_eq!(automatic_editor_height_for(544.0, 169.0), 333.0);
        assert_eq!(automatic_editor_height_for(544.0, 720.0), 230.0);
    }

    #[test]
    fn automatic_result_respects_reference_real_chrome_and_half_cap() {
        let height =
            |chrome, grid, rows, cap| automatic_height(chrome, grid, 86.0, rows, Some(cap));
        assert_eq!(height(65.0, 154.0, 0, 362.0), 226.0);
        assert_eq!(height(65.0, 74.0, 1, 362.0), 140.0);
        assert_eq!(height(65.0, 138.0, 3, 362.0), 166.0);
        assert_eq!(height(99.0, 138.0, 3, 362.0), 200.0);
        assert_eq!(height(65.0, 3114.0, 96, 362.0), 362.0);
        assert_eq!(height(65.0, 3114.0, 96, 232.0), 232.0);
        assert_eq!(height(99.0, 154.0, 0, 72.0), 72.0);
    }
}
