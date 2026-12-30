use super::*;
use crate::ui::layout;
use crate::ui::typography::styled_text;
/// A4: status banner (状态横幅) surfacing load/save/read-only/filter and errors.
pub(super) fn status_banner(
    state: &crate::AppState,
    muted: rune::Color,
    well: rune::Color,
    compact: bool,
    dark: bool,
) -> Option<El> {
    let grid = &state.grid;
    let mut lines: Vec<(String, String)> = Vec::new();
    if state.table_loading.is_some() {
        lines.push(("table-loading-banner".into(), "Loading table page…".into()));
    }
    if let Some(error) = crate::data_grid::binary_load::current_error(state) {
        lines.push(("table-binary-load-error".into(), error.to_owned()));
    }
    if let Some(error) = state.active_cell_preview_error() {
        lines.push(("pending-preview-error".into(), error.to_owned()));
    }
    if state.commit_loading.is_some() {
        lines.push((
            "commit-loading-banner".into(),
            "Saving staged changes…".into(),
        ));
    }
    if let Some(reason) = grid
        .read_only_reason()
        .filter(|_| !state.selected_bound_view())
    {
        lines.push((
            "grid-readonly".into(),
            t("query.gridReadOnly.tooltip").replace("{reason}", reason),
        ));
    }
    if let Some(filter) = &state.filter {
        lines.push((
            "grid-filter-active".into(),
            format!("Filter: {} contains \"{}\"", filter.column, filter.contains),
        ));
    }
    if let Some(error) = &state.fk_error {
        // "fk-error" kept for existing tests/consumers.
        lines.push(("fk-error".into(), error.clone()));
    }
    let view = state.selected_bound_view() && grid.has_page();
    if compact && lines.is_empty() && !view {
        return None;
    }
    let mut col_el = layout::full_column("grid-status-banner").gap(if compact { 2.0 } else { 4.0 });
    for (key, msg) in lines {
        let mut label = styled_text(msg.clone(), label_style(), muted);
        let mut notice = layout::full_row(key)
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(6.0)
            .fill(well);
        if compact {
            label = label.min_w(0.0).truncate();
            notice = notice.description(msg);
        }
        col_el = col_el.child(notice.child(label));
    }
    Some(col_el.children(crate::data_grid::view_grid_controls::status(state, dark)))
}

/// A4: pending/staged changes bar (待提交条) showing staged change count.
/// Commit/Rollback buttons remain in the footer for stable hit-testing and
/// compatibility with existing interactions.
pub(super) fn pending_changes_bar(
    state: &crate::AppState,
    muted: rune::Color,
    well: rune::Color,
) -> Option<El> {
    let dirty = state.grid.dirty_cells();
    if dirty == 0 || state.grid.read_only_reason().is_some() {
        // A zero-height child would still consume a panel gap.
        return None;
    }
    let mut bar = layout::full_row("pending-changes-bar")
        .h(28.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .fill(well)
        .child(styled_text(
            format!(
                "{dirty} pending change{} — use Commit/Rollback",
                if dirty == 1 { "" } else { "s" }
            ),
            label_style(),
            muted,
        ));
    if state.desktop.supports_native_cell_preview() && state.commit_loading.is_none() {
        let preview = crate::ui::button::action("pending-preview", t("tableData.preview"))
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .child(styled_text(t("tableData.preview"), label_style(), muted))
            .on_press_tx(crate::AppState::request_cell_preview);
        bar = bar.child(crate::ui::dialog::focused_enter(
            preview,
            "pending-preview".into(),
            crate::AppState::request_cell_preview,
        ));
        if state.cell_preview_loading() {
            bar = bar.child(
                styled_text(t("common.loading"), label_style(), muted)
                    .key("pending-preview-loading")
                    .role("status"),
            );
        }
    }
    Some(bar)
}

/// T5: foreign-key navigation bar with A4 breadcrumb trail.
pub(super) fn fk_parts(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    well: rune::Color,
    compact: bool,
    field_filter: Option<El>,
) -> (Option<El>, Option<El>) {
    let mut bar = row().key("fk-navigation").h(28.0).center_y();
    bar = if compact {
        bar.gap(4.0)
    } else {
        bar.w_full().gap(8.0)
    };
    if let Some((key, index)) = state.outbound_fk_of_focus() {
        let target = key
            .target_columns
            .get(index)
            .cloned()
            .unwrap_or_else(|| "?".into());
        let mut jump = row()
            .key("fk-go-to")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(well)
            .on_press(|state: &mut crate::AppState| state.go_to_referenced_row());
        let mut caption = styled_text(
            format!("\u{2192} {} · {}", key.target_table, target),
            label_style(),
            ink,
        );
        if compact {
            let target_label = format!("{} · {}", key.target_table, target);
            jump = jump
                .max_w(108.0)
                .role("button")
                .focusable(true)
                .label(target_label.clone())
                .help(target_label);
            caption = caption.min_w(0.0).truncate();
            jump = crate::ui::dialog::focused_enter(
                jump,
                "fk-go-to".into(),
                |state: &mut crate::AppState, _| {
                    state.go_to_referenced_row();
                },
            );
        }
        bar = bar.child(jump.child(caption));
    }
    let inbound_open = state.inbound_refs.is_some();
    let reference_label = if inbound_open {
        t("hub.closeInbound")
    } else {
        t("hub.inbound")
    };
    let see_references = move |state: &mut crate::AppState| {
        if inbound_open {
            state.close_inbound_refs();
        } else {
            state.load_inbound_refs();
        }
    };
    if state.selected_bound_table().is_none() {
        let references = row()
            .key("fk-referenced-by")
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(well)
            .child(styled_text(reference_label, label_style(), ink))
            .on_press(see_references);
        bar = bar.child(if compact {
            crate::ui::dialog::focused_enter(
                references
                    .role("button")
                    .label(reference_label)
                    .focusable(true),
                "fk-referenced-by".into(),
                move |state, _| see_references(state),
            )
        } else {
            references
        });
    }
    bar = bar.children(field_filter);
    let loading = state.inbound_loading.is_some();
    let loading_notice =
        || styled_text("scanning the references…", label_style(), muted).key("fk-inbound-loading");
    if loading && !compact {
        bar = bar.child(loading_notice());
    }
    let details_open =
        !state.fk_breadcrumbs.is_empty() || state.inbound_refs.is_some() || (compact && loading);
    let mut column = layout::stack("fk-bar", 4.0);
    // Legacy keeps its existing wrapper, ordering and geometry.
    let toolbar = if compact {
        Some(bar)
    } else {
        column = column.child(bar);
        None
    };
    if compact && loading {
        column = column.child(loading_notice());
    }
    // A4: breadcrumb trail of FK navigation steps.
    if !state.fk_breadcrumbs.is_empty() {
        let mut crumbs = layout::full_row("fk-breadcrumbs")
            .h(24.0)
            .gap(4.0)
            .center_y();
        for (i, crumb) in state.fk_breadcrumbs.iter().enumerate() {
            crumbs = crumbs.child(
                row()
                    .key(format!("fk-crumb-{i}"))
                    .h(22.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(well)
                    .child(styled_text(
                        format!("{} ›", crumb.label),
                        label_style(),
                        ink,
                    ))
                    .on_press(move |state: &mut crate::AppState| {
                        state.navigate_fk_breadcrumb(i);
                    }),
            );
        }
        crumbs = crumbs.child(
            styled_text(state.grid.table_label().to_owned(), label_style(), muted)
                .key("fk-crumb-current"),
        );
        column = column.child(crumbs);
    }
    if let Some(refs) = &state.inbound_refs {
        let mut list = layout::stack("fk-inbound-list", 4.0);
        if refs.is_empty() {
            list = list.child(
                styled_text(
                    "No table references this one".to_owned(),
                    label_style(),
                    muted,
                )
                .key("fk-inbound-empty"),
            );
        }
        for (index, reference) in refs.iter().enumerate() {
            list = list.child(
                layout::full_row(format!("fk-inbound-{index}"))
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(well)
                    .child(styled_text(
                        format!(
                            "\u{2190} {} · {} (references {})",
                            reference.table, reference.column, reference.referenced_column
                        ),
                        label_style(),
                        ink,
                    ))
                    .on_press(move |state: &mut crate::AppState| {
                        state.locate_inbound_ref(index);
                    }),
            );
        }
        column = column.child(list);
    }
    (toolbar, (!compact || details_open).then_some(column))
}
