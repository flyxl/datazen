//! Data controls for a catalog view opened in the shared table grid.
use crate::{i18n::t, ui::kit::kit, AppState};
use rune::{row, text, El};

use super::view::label_style;

pub(super) fn column_resize(
    owner: super::freeze::HeaderLease,
    column: u32,
    name: String,
    dark: bool,
) -> El {
    let color = kit(dark).c.border_focus;
    rune::el()
        .key(format!("table-head-resize-{column}"))
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(6.0)
        .role("separator")
        .label(name.clone())
        .hover(color.alpha(0.45))
        .on_drag(move |state: &mut AppState, drag, _| {
            if super::freeze::table_data_resize_lease(state) != Some(owner)
                || state.grid.column_name(column) != Some(name.as_str())
            {
                return;
            }
            if drag.phase == rune::Phase::Down {
                drag.data = state.grid.col_w(column);
                return;
            }
            let width = if drag.cancelled() {
                drag.data
            } else {
                (drag.data + drag.dx).max(60.0)
            };
            state.grid.set_col_w(column, width.round() as u32);
            if drag.phase == rune::Phase::Up && !drag.cancelled() {
                let table = state.grid.table_label().to_owned();
                let _ = state.set_table_column_width(&table, &name, width.round() as u32);
            }
        })
}

pub(super) fn ai_setup(state: &AppState, dark: bool) -> Option<El> {
    if state.native_ai_profiles.configured() {
        return None;
    }
    let key = "nl-filter-not-configured";
    let k = kit(dark);
    let label = t("common.aiNotConfigured");
    let open = |state: &mut AppState, _: &mut rune::Tx| state.open_settings(Some("ai"));
    let button = row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .h(28.0)
        .px(6.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .gap(4.0)
        .center_y()
        .shrink()
        .min_w(26.0)
        .max_w(250.0)
        .hover(k.c.surface_raised)
        .focusable(true)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .child(rune::icon(&crate::icons::ICON_SPARKLES, 14.0).color(k.c.text_faint))
        .child(
            text(label)
                .font(rune::TextStyle::new(11.0, 400.0))
                .color(k.c.text_faint)
                .min_w(0.0)
                .shrink()
                .truncate(),
        )
        .on_press_tx(open);
    Some(crate::ui::dialog::focused_enter(button, key.into(), open))
}

pub(super) fn selection(
    state: &AppState,
    dark: bool,
    fields: Option<El>,
    export: Option<El>,
    delete: Option<El>,
) -> El {
    let grid = &state.grid;
    let k = kit(dark);
    let select_all = select_all_checkbox(state, dark);
    let row = row()
        .key("table-grid-selection-bar")
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .px(8.0)
        .center_y()
        .gap(8.0)
        .fill(k.c.surface_base)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(select_all)
        .children(selection_summary(state, dark))
        .child(row().grow(1.0))
        .children(delete)
        .children(fields)
        .children(export);
    row
}

pub(super) fn selection_summary(state: &AppState, dark: bool) -> Option<El> {
    let selected = state.grid.selected_row_count();
    (selected > 0).then(|| {
        let label = t("tableData.selectedCount")
            .replace("{selected}", &selected.to_string())
            .replace("{total}", &state.grid.rows.to_string());
        text(label)
            .font(label_style())
            .color(kit(dark).c.text_faint)
    })
}

pub(super) fn select_all_checkbox(state: &AppState, dark: bool) -> El {
    let grid = &state.grid;
    crate::ui::toggle::Checkbox::new("table-data-select-all", grid.all_selected())
        .label(t("common.selectAll"))
        .disabled(grid.rows == 0 || grid.displayed_count() == 0)
        .on_toggle(|state: &mut crate::AppState| state.grid.toggle_select_all())
        .build(kit(dark))
}

pub(super) fn status(state: &AppState, dark: bool) -> Vec<El> {
    let grid = &state.grid;
    if !state.selected_bound_view() || !grid.has_page() {
        return Vec::new();
    }
    let mut banners = Vec::new();
    let k = kit(dark);
    let banner = |key, icon, message: El, ink, fill, border| {
        row()
            .key(key)
            .role("status")
            .w_full()
            .min_w(0.0)
            .min_h(29.0)
            .px(12.0)
            .py(5.0)
            .gap(6.0)
            .center_y()
            .fill(fill)
            .border_sides([0.0, 0.0, 1.0, 0.0], border)
            .child(rune::icon(icon, 14.0).color(ink))
            .child(message)
    };
    if grid.view_read_only_tip_until.is_some() {
        let notice = |key, label| {
            text(label)
                .key(key)
                .font(label_style())
                .color(k.c.warning.fg)
                .min_w(0.0)
                .shrink()
                .wrap()
        };
        let message = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .items_start()
            .child(notice(
                "table-read-only-title",
                t("tableData.readOnlyEditDisabled"),
            ))
            .child(notice(
                "table-read-only-reason",
                t("cellEditor.readOnly.view"),
            ));
        banners.push(banner(
            "grid-readonly",
            &crate::icons::ICON_SHIELD_ALERT,
            message,
            k.c.warning.fg,
            k.c.warning.fg.alpha(0.10),
            k.c.warning.fg.alpha(0.30),
        ));
    }
    if grid.primary_key_columns().is_empty() && grid.sort().is_none() {
        banners.push(banner(
            "table-no-primary-key-tip",
            &crate::icons::ICON_INFO,
            text(t("defaultSort.noPrimaryKey"))
                .font(label_style())
                .color(k.c.text_faint)
                .truncate(),
            k.c.text_faint,
            k.c.layer_02,
            k.c.border_base,
        ));
    }
    banners
}
