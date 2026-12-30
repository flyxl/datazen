use super::*;
use crate::ui::layout;
use crate::ui::typography::styled_text;
use crate::{constants::PAGE_SIZE_OPTIONS, AppState};
/// Range of rows actually delivered on this page. Unknown/estimated totals
/// never invent a range or an exact count; empty pages have no start offset.
fn delivered_row_range(page: u32, per_page: u32, rows: u32) -> (u64, u64) {
    if rows == 0 {
        return (0, 0);
    }
    let start = u64::from(page) * u64::from(per_page);
    (start + 1, start + u64::from(rows))
}

pub(super) fn table_data_pager(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    dark: bool,
    idle_status: Option<El>,
    live_table: bool,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let (from, to) = delivered_row_range(grid.page(), grid.page_size(), grid.rows);
    let total = match grid.row_count() {
        NativeTableRowCount::Exact(total) => total.to_string(),
        NativeTableRowCount::Estimated(total) => {
            t("pagination.rowCountEstimated").replace("{count}", &total.to_string())
        }
        NativeTableRowCount::Unknown => t("pagination.rowsUnknown").to_owned(),
    };
    let range = format!("{from}–{to} / {total}");
    let mut summary = row()
        .key("table-pager-summary")
        .grow(1.0)
        .min_w(if state.selected_bound_view() {
            48.0
        } else {
            0.0
        })
        .center_y()
        .gap(8.0)
        .child(
            styled_text(range.clone(), label_style(), muted)
                .key("grid-page-range")
                .min_w(0.0)
                .truncate()
                .help(range),
        );
    summary = with_edit_actions(summary, state, live_table, ink);
    let k = crate::ui::kit::kit(dark);
    let step = |id: &'static str,
                glyph: &'static rune::Icon,
                label: &'static str,
                enabled: bool,
                action: fn(&mut AppState)| {
        let button = row()
            .key(id)
            .role("button")
            .label(label)
            .help(label)
            .disabled(!enabled)
            .w(32.0)
            .min_w(32.0)
            .h(32.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .border(
                1.0,
                if enabled {
                    k.c.border_base
                } else {
                    k.c.border_base.alpha(0.50)
                },
            )
            .child(rune::icon(glyph, 16.0).color(if enabled { ink } else { muted.alpha(0.50) }));
        if enabled {
            crate::ui::dialog::on_activate(button.focusable(true), id.into(), move |state, _| {
                action(state)
            })
        } else {
            button
        }
    };
    let prev = step(
        "page-prev",
        &crate::icons::ICON_CHEVRON_LEFT,
        t("pagination.prev"),
        state.can_prev_table_page(),
        AppState::prev_table_page,
    );
    let next = step(
        "page-next",
        &crate::icons::ICON_CHEVRON_RIGHT,
        t("pagination.next"),
        state.can_next_table_page(),
        AppState::next_table_page,
    );
    let page_label = if fits_empty_page_label(grid.row_count(), grid.rows, grid.page()) {
        t("hub.pages").replace("{n}", "1").replace("{total}", "1")
    } else {
        table_page_text(grid)
    };
    let label_width = rune::memo::layout_size("grid-footer")
        .map_or(120.0, |[width, _]| (width - 292.0).clamp(58.0, 120.0));
    let controls = row()
        .key("table-pager-controls")
        .shrink()
        .center_y()
        .gap(4.0)
        .child(table_page_size_control(state, muted, dark, layer))
        .child(prev)
        .child(
            text(page_label)
                .key("grid-page-label")
                .w(label_width)
                .truncate()
                .align(rune::Align::Center)
                .font(label_style())
                .color(muted),
        )
        .child(next);
    layout::flexible_row("grid-footer")
        .h(39.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .fill(k.c.layer_02)
        .child(summary.children(idle_status.map(|status| status.shrink())))
        .child(controls)
}

fn table_page_size_control(
    state: &crate::AppState,
    muted: rune::Color,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    const KEY: &str = "table-page-size";
    let readout = || {
        styled_text(
            format!("{} {}", state.grid.page_size(), t("pagination.perPage")),
            label_style(),
            muted,
        )
        .key("grid-page-size-readout")
    };
    let Some(lease) = state.table_page_size_control_owner() else {
        return readout();
    };
    let (tab, session, read) = lease;
    if !state.table_page_size_editable() {
        return readout();
    }
    static LABELS: std::sync::LazyLock<[String; PAGE_SIZE_OPTIONS.len()]> =
        std::sync::LazyLock::new(|| PAGE_SIZE_OPTIONS.map(|size| size.to_string()));
    let current = state.grid.page_size().to_string();
    let toggle = move |s: &mut crate::AppState| {
        if s.table_page_size_control_owner() == Some(lease) && s.table_page_size_editable() {
            s.table_page_size_picker = (s.table_page_size_picker != Some(lease)).then_some(lease);
        }
    };
    let select = rune_kit::Select::new(KEY, LABELS.as_slice())
        .width(92.0)
        .appearance(rune_kit::SelectAppearance::Field)
        .label(t("pagination.perPage"))
        .current(Some(&current))
        .open(state.table_page_size_picker == Some(lease))
        .on_toggle(toggle)
        .on_close(move |s: &mut crate::AppState| {
            if s.table_page_size_picker == Some(lease) {
                s.table_page_size_picker = None;
            }
        })
        .on_choose(move |s: &mut crate::AppState, value, _| {
            if s.table_page_size_picker == Some(lease)
                && s.table_page_size_control_owner() == Some(lease)
            {
                s.table_page_size_picker = None;
                if let Ok(size) = value.parse() {
                    s.choose_table_page_size(tab, session, read, size);
                }
            }
        })
        .build(&crate::ui::kit::kit(dark), layer)
        .h(32.0);
    let trigger_key = format!("{KEY}-trigger");
    let select = select.on_key(move |s: &mut crate::AppState, event, tx| {
        // The Select field appends "-trigger" to its control ID. Match that
        // actual focused field even when Escape returned pointer-origin focus.
        if event.key != rune::Key::Enter
            || event.mods != rune::Mods::default()
            || tx.focused() != Some(trigger_key.as_str())
            || s.table_page_size_picker.is_some()
        {
            return false;
        }
        if !tx.key_repeat() {
            toggle(s);
        }
        true
    });
    layout::control_group("grid-page-size-readout", 4.0)
        .child(styled_text(t("pagination.perPage"), label_style(), muted))
        .child(select)
}

pub(super) fn fits_empty_page_label(count: NativeTableRowCount, rows: u32, page: u32) -> bool {
    // Only a delivered empty first page has the single-page display convention.
    matches!(count, NativeTableRowCount::Exact(0)) && rows == 0 && page == 0
}

#[cfg(test)]
mod table_pager_tests {
    use super::{delivered_row_range, fits_empty_page_label, NativeTableRowCount};

    #[test]
    fn only_exact_empty_first_page_uses_single_page_label() {
        use NativeTableRowCount::{Estimated, Exact, Unknown};
        assert!(fits_empty_page_label(Exact(0), 0, 0));
        assert!(!fits_empty_page_label(Exact(0), 0, 1)); // stale/page overshoot
        assert!(!fits_empty_page_label(Exact(0), 1, 0)); // inconsistent read
        assert!(!fits_empty_page_label(Exact(8), 0, 0)); // incomplete page
        assert!(!fits_empty_page_label(Estimated(0), 0, 0));
        assert!(!fits_empty_page_label(Unknown, 0, 0));
    }

    #[test]
    fn range_uses_delivered_rows_not_a_guessed_page_length() {
        assert_eq!(delivered_row_range(0, 25, 1), (1, 1));
        assert_eq!(delivered_row_range(1, 25, 4), (26, 29));
        assert_eq!(delivered_row_range(3, 25, 0), (0, 0));
        let (start, end) = delivered_row_range(u32::MAX, u32::MAX, u32::MAX);
        assert!(start > u64::from(u32::MAX) && end >= start);
    }
}

/// Prev / next paging over the table behind the loaded page, and host job markers.
pub(super) fn footer(
    state: &crate::AppState,
    ink: rune::Color,
    muted: rune::Color,
    dark: bool,
    live_table: bool,
    layer: &mut Vec<El>,
) -> El {
    let grid = &state.grid;
    let mut footer = layout::full_row("grid-footer").h(28.0).gap(8.0).center_y();
    let loading = if state.commit_loading.is_some() {
        Some(("commit-loading", "Saving…"))
    } else if state.table_loading.is_some() {
        Some(("table-loading", t("common.loading")))
    } else {
        None
    };
    footer.push_some(loading, |(key, message)| {
        row()
            .key(key)
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(6.0)
            .child(styled_text(message, label_style(), muted))
    });
    let step = |key: &str, label: &str, enabled: bool, action: fn(&mut AppState)| {
        let button = compact_button(key)
            .role("button")
            .disabled(!enabled)
            .child(styled_text(
                label,
                label_style(),
                if enabled { ink } else { muted },
            ));
        if enabled {
            button.on_press(action)
        } else {
            button
        }
    };
    // The text pager keeps Previous available on page one. Dispatch still checks the page.
    let prev = step(
        "page-prev",
        "‹ Prev",
        !state.table_page_size_change_in_flight(),
        AppState::prev_table_page,
    )
    .label(t("pagination.prev"));
    let next = step(
        "page-next",
        "Next ›",
        state.can_next_table_page(),
        AppState::next_table_page,
    );
    footer = footer
        .child(prev)
        .child(styled_text(table_page_text(grid), label_style(), muted).key("grid-page-label"))
        .child(next)
        .child(if state.table_page_size_control_owner().is_some() {
            row()
                .center_y()
                .gap(8.0)
                .child(table_page_size_control(state, muted, dark, layer))
                .child(styled_text(table_count_text(grid), label_style(), muted))
        } else {
            styled_text(
                format!("{} per page · {}", grid.page_size(), table_count_text(grid)),
                label_style(),
                muted,
            )
        });
    with_edit_actions(footer, state, live_table, ink)
}

fn with_edit_actions(parent: El, state: &AppState, live_table: bool, ink: rune::Color) -> El {
    if live_table
        || state.selected_bound_table().is_some()
        || state.grid.read_only_reason().is_some()
    {
        return parent;
    }
    let label = t("tableData.commit");
    let commit = crate::ui::dialog::on_activate(
        compact_button("commit-staged")
            .role("button")
            .label(label)
            .focusable(true)
            .child(styled_text(label, label_style(), ink)),
        "commit-staged".into(),
        AppState::request_table_commit,
    );
    let rollback = compact_button("rollback-staged")
        .child(styled_text(t("tableData.rollback"), label_style(), ink))
        .on_press(AppState::rollback_staged_edits);
    parent.child(commit).child(rollback)
}
