use datazen_ui_api::native_data_sync::{Operation, Page, ReviewRow, PAGE_SIZE};
use rune::{col, row, El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{card, count, label, nav_button, FILTERS};
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{field::TextField, kit::kit, theme::colors, toggle::Checkbox},
    views::data_sync::{
        compare_summary::CompareSummary,
        mapping_view::{display_table_name, table_matches_filter, CompareSummaryStats},
        DataSyncMappingStatus, DataSyncTableResult, TableDiffFilter,
    },
};

pub(in crate::views::native_transfer) fn compare(state: &AppState, dark: bool, height: f32) -> El {
    let form = &state.native_transfer.formal_sync;
    let c = colors(dark);
    let Some(comparison) = &form.comparison else {
        return card(dark)
            .key("data-sync-compare")
            .children(form.comparing().then(|| {
                row()
                    .center_y()
                    .justify_center()
                    .gap(8.0)
                    .child(label(t("sync.comparing"), dark).role("status"))
                    .child(nav_button(
                        "data-sync-cancel-compare",
                        t("common.cancel"),
                        None,
                        false,
                        dark,
                        Some(AppState::cancel_formal_sync_comparison),
                    ))
            }));
    };
    let [inserts, updates, deletes] = comparison
        .tables
        .iter()
        .fold([0, 0, 0], |[i, u, d], table| {
            [i + table.inserts, u + table.updates, d + table.deletes]
        });
    let summary = CompareSummary::<AppState>::new(CompareSummaryStats {
        inserts,
        updates,
        deletes,
        unchanged_tables: comparison
            .tables
            .iter()
            .filter(|table| table.inserts == 0 && table.updates == 0 && table.deletes == 0)
            .count(),
        incompatible: comparison.incompatible.len(),
    })
    .on_copy_report_tx(copy_report)
    .on_explain_diff(super::explanation::open)
    .explain_loading(state.native_transfer.sync_explanation.pending())
    .build(dark);
    let list = col()
        .key("data-sync-compare-table-list")
        .min_w(0.0)
        .gap(4.0)
        .padding(8.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], c.edge)
        .child(
            TextField::new("data-sync-table-search", &form.table_search)
                .height(32.0)
                .pad_x(8.0)
                .placeholder(t("common.searchTables"))
                .fill(c.surface_inset)
                .border(1.0, c.edge)
                .radius(8.0)
                .label(t("common.searchTables"))
                .on_edit(|s: &mut AppState| &mut s.native_transfer.formal_sync.table_search)
                .build(dark),
        )
        .child(table_filters(state, dark))
        .children(
            comparison
                .tables
                .iter()
                .map(|table| DataSyncTableResult {
                    source_table: table.table.source_table.clone(),
                    target_table: table.table.target_table.clone(),
                    insert_count: Some(table.inserts),
                    update_count: Some(table.updates),
                    delete_count: Some(table.deletes),
                    unchanged_count: Some(table.unchanged),
                    ..Default::default()
                })
                .chain(
                    comparison
                        .incompatible
                        .iter()
                        .map(|pair| DataSyncTableResult {
                            source_table: pair.source_table.clone(),
                            target_table: pair.target_table.clone(),
                            status: DataSyncMappingStatus::Incompatible,
                            ..Default::default()
                        }),
                )
                .filter(|table| {
                    table_matches_filter(table, form.table_filter, form.table_search.text.trim())
                })
                .map(|table| {
                    let id = table.source_table.clone();
                    let variant = if form.table.as_ref() == Some(&id) {
                        ButtonVariant::Neutral
                    } else {
                        ButtonVariant::GhostMuted
                    };
                    let mut caption = display_table_name(&table);
                    if table.status == DataSyncMappingStatus::Incompatible {
                        caption.push_str(" · ");
                        caption.push_str(t("sync.mappingIncompatible"));
                    }
                    Button::new(&caption)
                        .variant(variant)
                        .control_size(ControlSize::Regular)
                        .disabled(form.busy())
                        .on_press({
                            let id = id.clone();
                            move |s: &mut AppState| s.page_formal_sync(id.clone(), 0, None)
                        })
                        .build(kit(dark))
                        .key(format!("data-sync-compare-table-{id}"))
                        .w_full()
                }),
        );
    let detail = row_detail(state, dark);
    let layout = row()
        .w_full()
        .min_h((height - 321.0).max(150.0))
        .border(1.0, c.edge)
        .border_layout()
        .radius(8.0)
        .child(list.w(0.0).grow(1.0))
        .child(detail.w(0.0).grow(1.4).padding(8.0));
    col()
        .key("data-sync-compare")
        .w_full()
        .gap(0.0)
        .child(summary)
        .child(layout)
        .children(
            comparison
                .apply_unavailable
                .as_deref()
                .map(|reason| label(reason, dark).color(c.warning)),
        )
}

fn copy_report(state: &mut AppState, tx: &mut Tx) {
    if let Some(comparison) = &state.native_transfer.formal_sync.comparison {
        let report = comparison
            .tables
            .iter()
            .map(|table| {
                format!(
                    "{} → {} · +{} · ~{} · −{}",
                    table.table.source_table,
                    table.table.target_table,
                    table.inserts,
                    table.updates,
                    table.deletes
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        tx.copy(report);
    }
}

fn table_filters(state: &AppState, dark: bool) -> El {
    use TableDiffFilter::{All, Delete, Incompatible, Insert, Unchanged, Update};
    let selected = state.native_transfer.formal_sync.table_filter;
    row().gap(2.0).center_y().flex_wrap().children(
        [
            (All, "all", "sync.filter.all"),
            (Insert, "insert", "sync.filter.insert"),
            (Update, "update", "sync.filter.update"),
            (Delete, "delete", "sync.filter.delete"),
            (Unchanged, "unchanged", "sync.filter.unchanged"),
            (Incompatible, "incompatible", "sync.filter.incompatible"),
        ]
        .into_iter()
        .map(|(filter, key, caption)| {
            Button::new(t(caption))
                .variant(if selected == filter {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::GhostMuted
                })
                .control_size(ControlSize::Regular)
                .on_press(move |s: &mut AppState| {
                    s.native_transfer.formal_sync.table_filter = filter
                })
                .build(kit(dark))
                .key(format!("data-sync-table-filter-{key}"))
        }),
    )
}

fn row_filters(state: &AppState, dark: bool) -> El {
    let form = &state.native_transfer.formal_sync;
    row()
        .gap(2.0)
        .center_y()
        .flex_wrap()
        .children(form.table.iter().flat_map(|table| {
            FILTERS
                .into_iter()
                .enumerate()
                .map(|(index, (filter, caption))| {
                    let table = table.clone();
                    let variant = if form.filter == filter {
                        ButtonVariant::Neutral
                    } else {
                        ButtonVariant::GhostMuted
                    };
                    Button::new(t(caption))
                        .variant(variant)
                        .control_size(ControlSize::Regular)
                        .disabled(form.busy())
                        .on_press(move |s: &mut AppState| {
                            s.page_formal_sync(table.clone(), 0, filter)
                        })
                        .build(kit(dark))
                        .key(format!("data-sync-filter-{index}"))
                })
        }))
}

fn row_detail(state: &AppState, dark: bool) -> El {
    let form = &state.native_transfer.formal_sync;
    if let (Some(comparison), Some(table)) = (&form.comparison, &form.table) {
        if comparison
            .incompatible
            .iter()
            .any(|pair| &pair.source_table == table)
        {
            return col()
                .key("data-sync-row-diff")
                .gap(8.0)
                .child(label(table, dark))
                .child(label(t("sync.incompatibleHint"), dark).color(colors(dark).warning));
        }
    }
    let detail = col()
        .key("data-sync-row-diff")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(row_filters(state, dark))
        .child(
            label(
                form.table
                    .as_deref()
                    .unwrap_or_else(|| t("sync.rowDiffTab")),
                dark,
            )
            .color(colors(dark).fg),
        )
        .children(
            form.busy()
                .then(|| label(t("sync.loadingPage"), dark).role("status")),
        );
    let Some(page) = form
        .page
        .as_ref()
        .filter(|page| !form.busy() && form.table.as_deref() == Some(page.table.as_str()))
    else {
        return detail;
    };
    let columns = form
        .comparison
        .as_ref()
        .and_then(|comparison| {
            comparison
                .tables
                .iter()
                .find(|summary| summary.table.source_table == page.table)
        })
        .map_or(&[][..], |summary| summary.columns.as_slice());
    let rows = col()
        .key("data-sync-rows-content")
        .w_full()
        .min_w(0.0)
        .child(column_headers(columns, dark))
        .children(
            page.rows
                .is_empty()
                .then(|| label(t("sync.noRowDiffs"), dark)),
        )
        .children(
            page.rows
                .iter()
                .map(|change| change_row(state, dark, page, columns, change)),
        );
    let scroll = col()
        .key("data-sync-rows-scroll")
        .w_full()
        .min_w(0.0)
        .min_h(56.0)
        .max_h(280.0)
        .grow(1.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .child(rows);
    let options = &state.native_transfer.profiles.sync_options;
    let selection = [
        (
            Operation::Insert,
            options.insert,
            "sync.selectAllInsert",
            "sync.clearAllInsert",
        ),
        (
            Operation::Update,
            options.update,
            "sync.selectAllUpdate",
            "sync.clearAllUpdate",
        ),
        (
            Operation::Delete,
            options.delete,
            "sync.selectAllDelete",
            "sync.clearAllDelete",
        ),
    ];
    detail
        .child(
            row().w_full().gap(4.0).center_y().flex_wrap().children(
                selection
                    .into_iter()
                    .filter(|(_, enabled, _, _)| *enabled)
                    .map(|(operation, _, select, clear)| {
                        let mut matching = page
                            .rows
                            .iter()
                            .filter(|row| row.change.operation == operation)
                            .peekable();
                        let disabled = matching.peek().is_none();
                        let caption = t(
                            if !disabled && matching.all(|row| form.selected.contains(&row.id)) {
                                clear
                            } else {
                                select
                            },
                        );
                        Button::new(caption)
                            .variant(ButtonVariant::GhostMuted)
                            .control_size(ControlSize::Regular)
                            .disabled(disabled)
                            .help(t("sync.pageScope"))
                            .on_press(move |s: &mut AppState| {
                                s.toggle_formal_sync_page_selection(operation)
                            })
                            .build(kit(dark))
                            .key(format!("data-sync-select-page-{}", operation.as_str()))
                    }),
            ),
        )
        .child(crate::data_grid::scrollbars::vertical_panel::<AppState>(
            scroll,
            "data-sync-rows-scroll",
            "data-sync-rows-content",
            kit(dark),
        ))
        .child(
            row()
                .gap(4.0)
                .center_y()
                .flex_wrap()
                .child(nav_button(
                    "data-sync-page-prev",
                    t("sync.pagePrev"),
                    Some(false),
                    false,
                    dark,
                    (page.offset > 0)
                        .then_some(|s: &mut AppState, _: &mut Tx| s.step_formal_sync_page(false)),
                ))
                .child(label(
                    t("sync.pageOf")
                        .replace("{page}", &(page.offset / PAGE_SIZE + 1).to_string())
                        .replace(
                            "{total}",
                            &page.total.div_ceil(PAGE_SIZE).max(1).to_string(),
                        ),
                    dark,
                ))
                .child(nav_button(
                    "data-sync-page-next",
                    t("sync.pageNext"),
                    Some(true),
                    false,
                    dark,
                    (page.offset.saturating_add(PAGE_SIZE) < page.total)
                        .then_some(|s: &mut AppState, _: &mut Tx| s.step_formal_sync_page(true)),
                )),
        )
}

fn row_layout(dark: bool) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .px(6.0)
        .py(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], colors(dark).edge)
}

fn column_label(message: impl Into<String>, dark: bool) -> El {
    label(message, dark).w(0.0).min_w(0.0).grow(1.0).truncate()
}

fn column_headers(columns: &[String], dark: bool) -> El {
    row_layout(dark)
        .key("data-sync-row-column-headers")
        .fill(colors(dark).surface_alt)
        .child(row().w(18.0))
        .child(label(t("sync.op").to_uppercase(), dark).w(63.0))
        .child(label(t("sync.rowKey").to_uppercase(), dark).w(52.0))
        .children(
            columns
                .iter()
                .map(|name| column_label(name.to_uppercase(), dark)),
        )
}

fn change_row(
    state: &AppState,
    dark: bool,
    page: &Page,
    columns: &[String],
    review: &ReviewRow,
) -> El {
    let id = review.id;
    let change = &review.change;
    let operation = change.operation;
    let enabled = state.formal_sync_operation_enabled(operation);
    let plan = page.plan.clone();
    let table = page.table.clone();
    let c = colors(dark);
    let ink = match operation {
        Operation::Insert => c.success,
        Operation::Update => c.accent,
        Operation::Delete => c.danger,
        Operation::Unchanged => c.fg_muted,
    };
    let key = change
        .key
        .iter()
        .map(|value| datazen_ui_api::format_cell(Some(value)))
        .collect::<Vec<_>>()
        .join(", ");
    row_layout(dark)
        .key(format!("data-sync-diff-row-{id}"))
        .child(
            Checkbox::new(
                format!("data-sync-diff-selected-{id}"),
                state.native_transfer.formal_sync.selected.contains(&id),
            )
            .disabled(!enabled)
            .on_toggle(move |s: &mut AppState| {
                s.toggle_formal_sync_row(&plan, &table, id, operation);
            })
            .build(kit(dark))
            .w(18.0)
            .label(format!("{} {key}", change.operation.as_str())),
        )
        .child(
            row().w(63.0).child(
                row()
                    .px(4.0)
                    .radius(3.0)
                    .fill(ink.alpha(0.15))
                    .child(label(change.operation.as_str(), dark).color(ink)),
            ),
        )
        .child(label(key, dark).w(52.0).color(c.fg).truncate())
        .children(columns.iter().enumerate().map(|(index, _)| {
            let at = |values: Option<&[Option<serde_json::Value>]>| {
                values
                    .and_then(|values| values.get(index))
                    .map(|value| datazen_ui_api::format_cell(value.as_ref()))
            };
            let source = at(change.source_row.as_deref());
            let target = at(change.target_row.as_deref());
            match (source, target) {
                (Some(source), Some(target)) if source != target => col()
                    .w(0.0)
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(2.0)
                    .child(label(format!("{}  {source}", t("sync.sourceShort")), dark).truncate())
                    .child(label(format!("{}  {target}", t("sync.targetShort")), dark).truncate()),
                (Some(value), _) | (_, Some(value)) => column_label(value, dark).color(
                    if matches!(change.operation, Operation::Insert | Operation::Delete) {
                        ink
                    } else {
                        c.fg
                    },
                ),
                _ => column_label("—", dark),
            }
        }))
}
