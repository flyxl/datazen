//! Shared rendering of already-authorized retained Dashboard rows. The
//! board, history, and integer tiles own their data and action authority;
//! this module only presents the provided snapshot.
use super::native_overlay::notice;
use crate::ui::prelude::*;
use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;

pub(super) fn query_view_table(data: &NativeWorkflowDashboardTable, expanded: bool, k: &Kit) -> El {
    // Same authorized table, and same grid builder as retained History.
    // Bound the inline result; expanded presentation may still scroll it.
    let area = crate::ui::layout::flexible_column("dashboard-query-retained-table");
    let area = if expanded {
        area.flex_height()
    } else {
        area.h(248.0)
    };
    captured_grid(
        data,
        k,
        area,
        "dashboard.emptyResult",
        true,
        expanded.then_some("dashboard-retained-fullscreen-grid-viewport"),
    )
}

pub(super) fn captured_table(data: &NativeWorkflowDashboardTable, k: &Kit) -> El {
    let content = crate::ui::layout::stack("dashboard-exact-workflow-table", 4.0).child(notice(
        k,
        "dashboard-exact-output-captured",
        "dashboard.nativeWorkflowCaptured",
        false,
    ));
    captured_grid(
        data,
        k,
        content,
        "dashboard.nativeWorkflowNoRows",
        false,
        None,
    )
}

pub(super) fn query_history_table(data: &NativeWorkflowDashboardTable, k: &Kit) -> El {
    captured_grid(
        data,
        k,
        crate::ui::layout::flexible_column("dashboard-query-history-table"),
        "dashboard.emptyResult",
        true,
        Some("dashboard-history-grid-viewport"),
    )
}

fn captured_grid(
    data: &NativeWorkflowDashboardTable,
    k: &Kit,
    content: El,
    empty: &str,
    numbered: bool,
    pane: Option<&'static str>,
) -> El {
    let columns = data
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.data_type.as_str()));
    captured_cells(
        columns,
        &data.rows,
        data.truncated,
        k,
        content,
        empty,
        numbered,
        pane,
    )
}

// Use the same captured grid as other reports. Scalar snapshots contain no
// declared types, so leave that header line empty rather than guessing one.
pub(super) fn integer_table(data: &super::native_integer_tile::DisplayTable, k: &Kit) -> El {
    let kind = if data.integer_only { "INTEGER" } else { "" };
    let columns = data.columns.iter().map(|name| (name.as_str(), kind));
    captured_cells(
        columns,
        &data.rows,
        false,
        k,
        crate::ui::layout::flexible_stack("dashboard-integer-table", 4.0),
        "dashboard.nativeWorkflowNoRows",
        false,
        None,
    )
}

fn captured_cells<'a>(
    columns: impl ExactSizeIterator<Item = (&'a str, &'a str)>,
    rows: &[Vec<serde_json::Value>],
    truncated: bool,
    k: &Kit,
    mut content: El,
    empty: &str,
    numbered: bool,
    pane: Option<&'static str>,
) -> El {
    let populated = !rows.is_empty();
    if populated {
        content = content.flex_height();
    }
    let width = (columns.len() as f32 * 128.0 - 8.0).max(0.0) + if numbered { 48.0 } else { 0.0 };
    // Fullscreen and archived history share this presentation; ordinary tables,
    // scalar tiles and inline results keep their original measured width.
    // Widen the background/row only, not individual data columns. Wide data
    // still scrolls horizontally rather than compressing away its columns.
    let viewport_key = pane.unwrap_or("dashboard-exact-table-scroll");
    let presented = pane
        .and_then(|key| rune::memo::layout_with(key, |r| r[2]))
        .filter(|w| w.is_finite())
        .unwrap_or(0.0);
    let width = width.max(presented);
    if pane.is_some() {
        content = content.border(1.0, k.c.border_base);
    }
    let mut grid = col().key("dashboard-exact-data-grid").w(width).min_w(width);
    let mut headers = row().key("dashboard-exact-data-headers").gap(8.0);
    if pane.is_some() {
        headers = headers.w_full();
    }
    if populated {
        headers = headers.sticky_top(0.0).shrink().fill(k.c.layer_02);
    }
    headers.push_if(numbered, || {
        k.muted_text("#", k.ty.text_xsmall)
            .role("columnheader")
            .w(40.0)
            .px(8.0)
    });
    for (index, (name, kind)) in columns.enumerate() {
        headers = headers.child(
            col()
                .key(format!("dashboard-exact-column-{index}"))
                .w(120.0)
                .child(typography::strong_caption(k, name.to_owned()).truncate())
                .child(typography::caption(k, kind.to_owned()).truncate()),
        );
    }
    grid = grid.child(headers);
    for (index, values) in rows.iter().enumerate() {
        let mut cells = row()
            .key(format!("dashboard-exact-value-row-{index}"))
            .h(28.0)
            .shrink()
            .center_y()
            .gap(8.0);
        cells.push_if(numbered, || {
            k.muted_text((index + 1).to_string(), k.ty.text_xsmall)
                .role("rowheader")
                .key(format!("dashboard-query-retained-row-number-{index}"))
                .w(40.0)
                .px(8.0)
        });
        for (ordinal, value) in values.iter().enumerate() {
            let value = match value {
                serde_json::Value::Null => "NULL".to_owned(),
                serde_json::Value::String(value) => value.clone(),
                value => value.to_string(),
            };
            cells = cells.child(
                k.base_text(value, k.ty.text_xsmall)
                    .key(format!("dashboard-exact-cell-{index}-{ordinal}"))
                    .w(120.0)
                    .selectable(true)
                    .truncate(),
            );
        }
        grid = grid.child(cells);
    }
    let viewport = crate::ui::layout::flexible_column(viewport_key);
    content = content.child(if populated {
        viewport.flex_height().scroll_xy().child(grid)
    } else {
        viewport.scroll_x().child(grid)
    });
    content.push_if(rows.is_empty(), || {
        notice(k, "dashboard-exact-no-rows", empty, false)
    });
    content.push_if(truncated, || {
        notice(
            k,
            "dashboard-exact-truncated",
            "dashboard.nativeWorkflowTruncated",
            false,
        )
    });
    content
}
