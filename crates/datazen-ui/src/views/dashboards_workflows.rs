//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use super::dashboard::native_delete;

use crate::constants::*;
use crate::i18n::t;
use crate::icons::{self, section_icon, ICON_DASHBOARDS, ICON_PLUS, ICON_REFRESH};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{Section, TableView, Tool};
use crate::ui::field::TextField;
use crate::{splitter, sql_editor};
use datazen_ui_api::{
    ColumnDraft, ConnectionProfile, DashboardWidget, MemoryWorkspace, ProgressSnapshot, QueryApi,
    Setting, SettingsApi, TabKind, Workflow, WorkflowStepResult, WorkspaceApi,
};
use rune::tok::{self, type_};
use rune::{col, row, text, Color, Cx, El};

use crate::ui::palette;
use rune::{icon, FileDialogOptions, ScrollSpec, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::ui::kit::kit;

// The workflows section arms in `views/workspace.rs` route to the page
// port (`views/workflow/workflow_page.rs`, T145) — the lite inline editor
// this module carried until that swap is retired with it.
/// The dashboards page: the widget list. An empty list has its own state.
pub fn dashboards_page(
    state: &AppState, theme: tok::Theme, dark: bool, body_overlays: &mut Vec<El>,
) -> El {
    if state.uses_exact_dashboard_route() {
        return super::dashboard::native_selected::page(state, theme, dark, body_overlays);
    }
    let k = kit(dark);
    let mut page = col().key("dashboards-page").w_full().grow(1.0).min_h(0.0).fill(k.c.page);
    let board = match state.desktop.native_dashboard_board() {
        Ok(None) => return page.child(first_board_view(state, k)),
        Ok(Some(board)) => Some(board),
        // The demo/older adapter keeps its already supported report UI.
        Err(error) if error == datazen_ui_api::DESKTOP_NOT_IMPLEMENTED => None,
        Err(error) => return page.child(dashboard_read_error("dashboard-board-error", error, k)),
    };
    let native = board.is_some();
    let widgets = if let Some(board) = &board {
        page = page.child(selected_board_marker(board.clone(), k));
        // Count actual report rows, not the demo fallback or a fabricated zero.
        let widgets = match state.desktop.dashboard_widgets() {
            Ok(widgets) => widgets,
            Err(error) => return page.child(dashboard_read_error("dashboard-report-read-error", error, k)),
        };
        page = page.child(native_report_toolbar(state, board, widgets.len(), k, dark)
            .children(native_delete::action(state, k, board, None)))
            .children(super::dashboard::native_rename::notice(state, board, k));
        page = page.children(native_delete::notice(state, k));
        widgets
    } else {
        state.host_widgets()
    };
    let basic = state.basic_dashboard_sql_draft.is_some();
    let typed = state.dashboard_sql_add.is_some() || basic;
    if basic {
        if let Some(board) = &board {
            super::dashboard::native_basic_sql_draft::overlay(state, &board.id, dark, body_overlays);
        }
    } else if typed {
        super::dashboard::native_stock_create::overlay(state, dark, body_overlays);
    }
    if !native || state.dashboard_report_open && !typed && !state.stock_sql_prepare_failed {
        let active_session = !native || state.desktop.native_dashboard_report_session_open();
        page = page.child(widget_form(state, k, dark, native, active_session));
        if !active_session {
            page = page.child(text(t("dashboard.reportNeedsConnection"))
                .key("dashboard-report-needs-connection").role("status")
                .w_full().shrink().px(16.0).py(8.0)
                .font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
        }
    }
    if state.stock_sql_prepare_failed {
        page = page.child(Button::new(t("common.cancel"))
            .on_press(|s: &mut AppState| s.cancel_native_dashboard_report())
            .build(k).key("dashboard-report-prepare-cancel"));
    }
    if let Some(error) = state.widget_error.as_ref().filter(|_| !typed && (!native || state.dashboard_report_open)) {
        page = page.child(
            text(error.clone())
                .key("widget-form-error")
                .w_full()
                .shrink()
                .px(16.0)
                .py(8.0)
                .font(k.ty.text_xsmall)
                .color(k.c.danger.fg)
                .fill(k.alpha(k.c.danger.fg, 0.06))
                .wrap()
                .selectable(true),
        );
    }
    // In the real board Add is the final grid cell, including when no
    // reports exist; opening an inline draft suppresses just that cell.
    if let Some(board) = &board {
        if state.desktop.supports_native_dashboard_widget_title_edit() {
            use super::dashboard::native_widget_edit;
            let edit = native_widget_edit::overlay(state, &board.id, dark, k, body_overlays);
            body_overlays.extend(edit);
            page = page.children(native_widget_edit::notice(state, &board.id, k));
        }
        let history = state.desktop.read_native_dashboard(&board.id).ok().flatten().and_then(|readback| {
            super::dashboard::native_query_history::overlay(state, &board.id, &readback.widgets, dark, k)
        });
        return page.child(native_report_grid(state, board, &widgets, theme, k)).children(history);
    }
    if widgets.is_empty() {
        // The demo's original widget-empty treatment.
        return page.child(
            col()
                .key("dashboard-empty")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .gap(12.0)
                .px(16.0)
                .child(
                    icon(&ICON_DASHBOARDS, 40.0)
                        .key("dashboard-empty-icon")
                        .color(k.alpha(k.c.text_faint, 0.40)),
                )
                .child(
                    text(t("dashboard.empty"))
                        .key("dashboard-empty-message")
                        .font(k.ty.body)
                        .color(k.c.text_faint)
                        .align(rune::Align::Center)
                        .wrap(),
                ),
        );
    }
    let mut list = col()
        .key("dashboard-widget-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec { stick_bottom: false });
    for widget in &widgets {
        list = list.child(report_tile(state, widget, theme, k, false, None, None));
    }
    page.child(list)
}

fn report_tile(
    state: &AppState, widget: &DashboardWidget, theme: tok::Theme, k: &rune_kit::Kit,
    native: bool, delete: Option<El>, report: Option<(Option<El>, El)>,
) -> El {
    let (action, body) = report.unwrap_or_else(|| (None, bar_chart(state, widget.id, theme)));
    let tile = col()
        .key(format!("widget-{}", widget.id))
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .radius(8.0)
        .shrink()
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(
            super::dashboard::chart_widget_tile::card_header_shell(
                format!("widget-head-{}", widget.id),
                text(if native { widget.title.clone() } else {
                    format!("#{} · {} · {}", widget.id, widget.title, widget.kind)
                })
                .font(type_::LABEL)
                .color(theme.text),
            )
                .h(24.0)
                .children(action)
                .children(delete),
        )
        .child(body);
    if native { tile.w_full().min_w(0.0).h(320.0) } else { tile.w_full() }
}

fn native_report_grid(
    state: &AppState, board: &datazen_ui_api::NativeDashboardBoard, widgets: &[DashboardWidget],
    theme: tok::Theme, k: &rune_kit::Kit,
) -> El {
    use datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart;
    let readback = state.desktop.read_native_dashboard(&board.id).ok().flatten();
    let available = rune::memo::layout_with("dashboard-report-grid", |rect| rect[2]);
    let (columns, width) = dashboard_column_geometry(available);
    let count = widgets.len() + usize::from(!state.dashboard_report_open);
    let grid = col().key("dashboard-report-grid").w_full().min_w(0.0).gap(12.0).equal_columns(columns)
        .children((0..count).map(|index| match widgets.get(index) {
                Some(widget) => {
                    let exact = readback.as_ref().filter(|data| data.board.id == board.id).and_then(|data| {
                        let mut matches = data.widgets.iter().filter(|exact| {
                            exact.source == (LegacyDefaultChart { native_id: widget.id })
                                && exact.title == widget.title
                        });
                        let exact = matches.next()?;
                        matches.next().is_none().then_some(exact)
                    });
                    let delete = exact.and_then(|exact| native_delete::action(state, k, board, Some(exact)));
                    let report = state.desktop.supports_native_legacy_dashboard_report().then(|| {
                        match exact {
                            Some(exact) => {
                                let (action, body) = super::dashboard::native_legacy_report::view(state, &board.id, exact, widget.id, k);
                                (Some(action), body)
                            }
                            None => (None, text(t("dashboard.legacyReportUnavailable")).role("status")
                                .key(format!("dashboard-legacy-run-{}-unavailable", widget.id))
                                .wrap().color(k.c.text_muted)),
                        }
                    });
                    let report = if state.desktop.supports_native_dashboard_sql_add()
                        && !state.desktop.supports_native_legacy_dashboard_report()
                    {
                        let edit = exact.and_then(|exact| super::dashboard::native_widget_edit::button(
                            state, &board.id, exact, datazen_ui_api::native_dashboard_widget_edit::Source::SavedSqlReport, k,
                        ));
                        let body = exact.and_then(|identity| scheduled_report_chart(state, &board.id, identity, widget.id, theme, k))
                            .unwrap_or_else(|| bar_chart(state, widget.id, theme));
                        let history = exact.filter(|identity| state.desktop.native_dashboard_query_run_scope(
                            &board.id, &identity.id, &identity.workflow_id).is_some())
                            .map(|identity| super::dashboard::native_query_history::button(&board.id, identity, k));
                        Some((Some(row().gap(4.0).children(history).children(edit)), body))
                    } else {
                        report
                    };
                    report_tile(state, widget, theme, k, true, delete, report)
                },
                None => add_report_tile(k, width),
            }));
    col().key(if widgets.is_empty() { "dashboard-empty" } else { "dashboard-widget-list" })
        .w_full().grow(1.0).min_h(0.0).padding(16.0)
        .scroll(ScrollSpec { stick_bottom: false }).child(grid)
}

/// CSS auto-fill geometry through the existing Native equal-column layout.
pub(super) fn dashboard_column_geometry(available: Option<f32>) -> (usize, f32) {
    const GAP: f32 = 12.0;
    const MIN: f32 = 420.0;
    let available = available.filter(|w| w.is_finite() && *w > 0.0).unwrap_or(MIN);
    let columns = (((available + GAP) / (MIN + GAP)).floor() as usize).max(1);
    let width = (available - GAP * (columns - 1) as f32) / columns as f32;
    (columns, width)
}

#[cfg(test)]
#[test]
fn dashboard_column_geometry_uses_the_scroll_content_box() {
    assert_eq!(dashboard_column_geometry(Some(400.0)), (1, 400.0));
    assert_eq!(dashboard_column_geometry(Some(851.0)), (1, 851.0));
    assert_eq!(dashboard_column_geometry(Some(852.0)), (2, 420.0));
    assert_eq!(dashboard_column_geometry(Some(880.0)), (2, 434.0));
    assert_eq!(dashboard_column_geometry(Some(960.0)), (2, 474.0));
    assert_eq!(dashboard_column_geometry(Some(f32::NAN)), (1, 420.0));
}

fn dashboard_read_error(key: &str, error: String, k: &rune_kit::Kit) -> El {
    col().w_full().grow(1.0).center().padding(16.0).child(
        text(error).key(key).color(k.c.danger.fg).wrap(),
    )
}

fn selected_board_marker(board: datazen_ui_api::NativeDashboardBoard, k: &rune_kit::Kit) -> El {
    // React's 32pt selected entry plus the strip's 1pt edge. This is an
    // identity marker for the single persisted board, never a tab button.
    row().key("dashboard-selected-board").w_full().h(33.0).shrink()
        .fill(k.c.layer_02).border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            col().key(format!("dashboard-selected-board-{}", board.id)).h(32.0).max_w(145.0).shrink()
                .fill(k.c.page).border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
                .child(
                    row().h(30.0).px(12.0).center_y().child(
                        text(board.name).key("dashboard-selected-board-title")
                            .font(k.ty.text_xsmall_medium).color(k.c.text_base)
                            .max_w(120.0).truncate(),
                    ),
                )
                .child(
                    row().key("dashboard-selected-board-indicator")
                        .pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0).fill(k.c.bg_accent),
                ),
        )
}

pub(super) fn report_toolbar(
    state: &AppState, board: &datazen_ui_api::NativeDashboardBoard, count: usize, k: &rune_kit::Kit, dark: bool,
) -> El {
    // React's existing report toolbar is 28pt controls + 6pt vertical insets
    // + 1pt bottom edge. Keep real count/actions in that space, not filler.
    row().key("dashboard-report-actions").w_full().h(41.0).shrink()
        .px(12.0).gap(4.0).center_y()
        .fill(k.c.page).border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(super::dashboard::native_rename::title(state, board, k, dark))
        .child(text(t("dashboard.widgetCount").replace("{count}", &count.to_string()))
            .key("dashboard-report-count").role("status")
            .font(k.ty.text_xsmall_medium).color(k.c.text_muted).truncate())
        .child(row().grow(1.0).min_w(0.0).a11y_hidden())
}

fn native_report_toolbar(
    state: &AppState, board: &datazen_ui_api::NativeDashboardBoard, count: usize, k: &rune_kit::Kit, dark: bool,
) -> El {
    if state.desktop.supports_native_legacy_dashboard_report() {
        return report_toolbar(state, board, count, k, dark);
    }
    let mut refresh = Button::new(t("dashboard.refreshAll"))
        .variant(ButtonVariant::Ghost).control_size(ControlSize::Large).icon(&ICON_REFRESH);
    if count == 0 {
        // No fake action when there is nothing to refresh.
        refresh = refresh.disabled(true);
    } else {
        refresh = refresh.on_press(|state: &mut AppState| {
            if state.desktop.supports_native_dashboard_sql_add() {
                state.refresh_visible_dashboard_reports(false);
            } else {
                state.refresh_widget_bars();
            }
        });
    }
    report_toolbar(state, board, count, k, dark).child(refresh.build(k).key("widget-refresh"))
}

fn widget_refresh(k: &rune_kit::Kit) -> El {
    Button::new(t("dashboard.refreshWidget"))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .icon(&ICON_REFRESH)
        .on_press(|state: &mut AppState| state.refresh_widget_bars())
        .build(k)
        .key("widget-refresh")
}

fn add_report_tile(k: &rune_kit::Kit, width: f32) -> El {
    let open = |s: &mut AppState, tx: &mut Tx| {
        s.begin_native_dashboard_report();
        if inline_report_active(s) {
            tx.focus("widget-title-input", tx.by_keys());
        }
    };
    let tile = super::dashboard::dashboard_panel::add_widget_control::<AppState>(
        k, width, false, None,
    ).on_press_tx(open).min_w(0.0).h(320.0);
    crate::ui::dialog::focused_enter(tile, "dashboard-add-widget".into(), open)
}

fn inline_report_active(s: &AppState) -> bool {
    s.active == Section::Dashboards && s.dashboard_report_open
        && s.basic_dashboard_sql_draft.is_none() && s.dashboard_sql_add.is_none()
        && !s.stock_sql_prepare_failed && !s.uses_exact_dashboard_route()
}

fn cancel_inline_report(s: &mut AppState, tx: &mut Tx) {
    if inline_report_active(s) {
        s.cancel_native_dashboard_report();
        tx.return_focus("dashboard-add-widget", tx.by_keys() || tx.focus_visible());
    }
}

fn inline_field_escape(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != rune::Key::Escape || ev.mods != rune::Mods::default()
        || !inline_report_active(s) || !tx.by_keys()
        || s.widget_title.preedit().is_some() || s.widget_query.preedit().is_some()
    { return false; }
    if !tx.key_repeat() { cancel_inline_report(s, tx); }
    true
}

fn widget_form(
    state: &AppState,
    k: &rune_kit::Kit,
    dark: bool,
    native: bool,
    active_session: bool,
) -> El {
    let title = TextField::new("widget-title-input", &state.widget_title)
        .height(28.0).width(164.0).shrink().pad_x(8.0).radius(k.radius.sm)
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .placeholder(t("dashboard.widgetTitlePlaceholder")).label(t("dashboard.widgetTitle"))
        .on_edit(|state: &mut AppState| &mut state.widget_title).on_key(inline_field_escape).build(dark);
    let query = TextField::new("widget-query-input", &state.widget_query)
        .height(28.0).width(280.0).shrink().pad_x(8.0).radius(k.radius.sm)
        .fill(k.c.bg_base).border(1.0, k.c.border_base)
        .placeholder(t("dashboard.sql")).label(t("dashboard.sql"))
        .on_edit(|state: &mut AppState| &mut state.widget_query).on_key(inline_field_escape).build(dark);
    let label = t("common.save");
    let mut save = row().key("widget-save").h(28.0).px(12.0).gap(4.0).center()
        .radius(k.radius.md)
        .fill(if active_session { k.c.bg_accent } else { k.c.surface_weak })
        .role("button").label(label)
        .child(icon(&ICON_PLUS, 14.0)
            .color(if active_session { k.c.submit_icon } else { k.c.text_faint }).a11y_hidden())
        .child(text(label).font(k.ty.text_xsmall_medium)
            .color(if active_session { k.c.submit_fg } else { k.c.text_faint }).a11y_hidden());
    if active_session {
        save = save.hover(k.alpha(k.c.submit_hover, 0.8))
            .focus_ring(2.0, 2.5, k.c.border_focus).focusable(true)
            .on_press(move |state: &mut AppState| {
                if native {
                    state.save_native_dashboard_report();
                } else {
                    state.save_widget_form();
                }
            });
    } else {
        save = save.disabled(true);
    }
    let form = row().key("widget-form").w_full().shrink().gap(8.0)
        .px(16.0).py(8.0).items_center().flex_wrap()
        .fill(k.c.surface_weak).border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(title).child(query).child(save);
    if native {
        let cancel = Button::new(t("common.cancel")).variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large).on_press_tx(cancel_inline_report)
            .build(k).key("widget-cancel");
        form.child(crate::ui::dialog::focused_enter(cancel, "widget-cancel".into(), cancel_inline_report))

    } else {
        form.child(widget_refresh(k))
    }
}

fn first_board_view(state: &AppState, k: &rune_kit::Kit) -> El {
    let label = t("dashboard.createFirstBoard");
    let board_name = t("dashboard.defaultName").to_owned();
    let mut hero = col().key("dashboard-empty-boards").w_full().grow(1.0).min_h(0.0)
        .center().gap(12.0).px(16.0)
        .child(icon(&ICON_DASHBOARDS, 40.0).color(k.alpha(k.c.text_faint, 0.4)))
        .child(text(t("dashboard.emptyBoards")).font(k.ty.body).color(k.c.text_faint).align(rune::Align::Center).wrap())
        .child(
            row().key("dashboard-create-first").h(28.0).px(8.0).gap(4.0).center()
                .radius(k.radius.md).fill(k.c.bg_accent).hover(k.alpha(k.c.submit_hover, 0.8))
                .focus_ring(2.0, 2.5, k.c.border_focus).role("button").label(label).focusable(true)
                .child(icon(&ICON_PLUS, 14.0).color(k.c.submit_icon).a11y_hidden())
                .child(text(label).font(k.ty.text_xsmall_medium).color(k.c.submit_fg).a11y_hidden())
                .on_press(move |state: &mut AppState| state.create_first_dashboard(&board_name)),
        );
    if let Some(error) = state.dashboard_create_error.as_ref() {
        hero = hero.child(text(error.clone()).key("dashboard-create-error").color(k.c.danger.fg).wrap());
    }
    hero
}

// The existing WidgetBars delivery carries a String. At this one compatibility
// edge identify only the complete, fixed host messages; never infer a
// connection failure from a database's own error text or translate its payload.
fn legacy_basic_report_error(error: &str) -> &str {
    let key = match error {
        "This report has no saved SQL connection. Choose a connection and save the report again." => "dashboard.legacyBasicUnbound",
        "Open the report's saved SQL connection before running it." => "dashboard.legacyBasicWrongConnection",
        "Select the report's saved SQL database before running it." => "dashboard.legacyBasicWrongDatabase",
        "The SQL connection changed before the widget could run." => "dashboard.legacyBasicConnectionChanged",
        "The dashboard report identity is ambiguous." => "dashboard.legacyBasicAmbiguous",
        _ => return error,
    };
    t(key)
}

#[cfg(test)]
mod legacy_basic_locale_tests {
    use super::legacy_basic_report_error;
    use crate::i18n::with_language;
    use datazen_ui_api::BuiltinLanguage;

    #[test]
    fn only_exact_legacy_host_messages_get_localized() {
        let cases = [
            ("This report has no saved SQL connection. Choose a connection and save the report again.", "此报表没有保存 SQL 连接。请打开所需连接，然后保存一份新报表。"),
            ("Open the report's saved SQL connection before running it.", "请先打开此报表保存的 SQL 连接，再运行报表。"),
            ("Select the report's saved SQL database before running it.", "请先选择此报表保存的 SQL 数据库，再运行报表。"),
            ("The SQL connection changed before the widget could run.", "报表运行前，SQL 连接已切换。请重新打开此报表的连接后再试。"),
            ("The dashboard report identity is ambiguous.", "无法唯一确认此看板报表。"),
        ];
        with_language(BuiltinLanguage::English, || {
            for (wire, _) in cases { let en = if wire == cases[0].0 { "This report has no saved SQL connection. Open the intended connection and save a new report." } else { wire }; assert_eq!(legacy_basic_report_error(wire), en); }
        });
        with_language(BuiltinLanguage::SimplifiedChinese, || {
            for (en, zh) in cases { assert_eq!(legacy_basic_report_error(en), zh); }
            let raw = "SQL driver: Open the report's saved SQL connection before running it.";
            assert_eq!(legacy_basic_report_error(raw), raw);
        });
    }
}

/// A bar chart drawn with color blocks — the port's integers, no chart library.
/// The zero bar keeps a visible sliver and its label. E2: the bars come
/// from the widget's cache entry — the render never queries the widget's
/// data; a read in flight, its failure sentence or the not-loaded hint
/// each say themselves instead of a phantom empty chart.
pub(super) fn scheduled_report_chart(state: &AppState, board: &str,
    widget: &datazen_ui_api::NativeDashboardWidgetIdentity, native_id: u64,
    theme: tok::Theme, k: &rune_kit::Kit) -> Option<El> {
    use datazen_ui_api::NativeDashboardQueryRunStatus as Status;
    let run = state.desktop.latest_native_dashboard_scheduled_run(board, &widget.id, &widget.workflow_id)?;
    let body = match run.summary.status {
        Status::SqlError => text(t("dashboard.runError")).role("status").color(k.c.danger.fg),
        Status::Timeout => text(t("dashboard.runTimeout")).role("status").color(k.c.danger.fg),
        Status::Succeeded => {
            let bars: Vec<_> = run.table.rows.iter().filter_map(|row| {
                let label = row.first()?;
                let label = label.as_str().map_or_else(|| label.to_string(), str::to_owned);
                let value = row.get(1)?;
                let value = value.as_u64().and_then(|n| u32::try_from(n).ok())
                    .or_else(|| value.as_str()?.trim().parse().ok()).unwrap_or(0);
                Some((label, value))
            }).collect();
            render_bars(&bars, native_id, theme, 120.0)
        }
    };
    Some(col().key("dashboard-scheduled-result").w_full()
        .children(run.alert_fired.then(|| report_alert_badge(k.c.text_base))).child(body))
}

pub fn bar_chart(state: &AppState, id: u64, theme: tok::Theme) -> El {
    let chart = bar_chart_sized(state, id, theme, 120.0);
    if state.widget_bars.get(&id).is_some_and(|result| !result.loading
        && state.desktop.native_dashboard_bar_alert_fired(id, result.generation)) {
        col().w_full().child(report_alert_badge(theme.text_secondary)).child(chart)
    } else {
        chart
    }
}

pub(super) fn report_alert_badge(color: Color) -> El {
    row().key("dashboard-report-alert-fired").role("status").shrink().gap(4.0).center_y()
        .child(icon(&crate::icons::ICON_ALERT_TRIANGLE, 14.0).color(color))
        .child(text(t("dashboard.alertFired")).font(type_::LABEL).color(color))
}

pub(super) fn bar_chart_sized(state: &AppState, id: u64, theme: tok::Theme, chart_height: f32) -> El {
    let notice = match state.widget_bars.get(&id) {
        None => Some("the widget's data is not loaded — refresh the page".to_owned()),
        Some(WidgetBarsState { loading: true, .. }) => {
            Some("reading the widget's data…".to_owned())
        }
        Some(WidgetBarsState {
            error: Some(error), ..
        }) => Some(legacy_basic_report_error(error).to_owned()),
        Some(WidgetBarsState { bars: Some(_), .. }) => None,
        Some(WidgetBarsState { bars: None, .. }) => {
            Some("the widget's data is not loaded — refresh the page".to_owned())
        }
    };
    if let Some(sentence) = notice {
        return row()
            .key(format!("widget-chart-notice-{id}"))
            .role("status")
            .w_full()
            .h(120.0)
            .px(8.0)
            .center_y()
            .child(
                text(sentence).w_full().wrap()
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
    }
    let bars = state
        .widget_bars
        .get(&id)
        .and_then(|entry| entry.bars.clone())
        .unwrap_or_default();
    render_bars(&bars, id, theme, chart_height)
}

fn render_bars(bars: &[(String, u32)], id: u64, theme: tok::Theme, chart_height: f32) -> El {
    let max = bars
        .iter()
        .map(|(_, value)| *value)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut chart = row()
        .key(format!("widget-chart-{id}"))
        .w_full()
        .h(chart_height)
        .gap(10.0);
    for (label, value) in bars {
        let height = if *value == 0 {
            2.0
        } else {
            12.0 + (*value as f32 / max as f32) * (chart_height - 36.0)
        };
        chart = chart.child(
            col()
                .key(format!("widget-bar-{id}-{label}"))
                .w(46.0)
                .gap(4.0)
                .child(
                    row()
                        .key(format!("widget-block-{id}-{label}"))
                        .w(30.0)
                        .h(height)
                        .radius(3.0)
                        .fill(palette::chart_bar_accent(false)),
                )
                .child(
                    text(format!("{label} {value}"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    }
    chart
}

/// The tools page: one switcher, three tools. Sync, compare, transfer.
pub fn workflow_yaml(name: &str, steps: &[String]) -> String {
    let mut out = format!("name: {name}\nsteps:\n");
    for step in steps {
        out.push_str(&format!("  - {step}\n"));
    }
    out
}
pub fn next_connection(workspace: &MemoryWorkspace, current: &str) -> String {
    let ids: Vec<String> = workspace
        .connections()
        .iter()
        .map(|profile| profile.id.clone())
        .collect();
    match ids.iter().position(|id| id == current) {
        Some(index) => ids[(index + 1) % ids.len()].clone(),
        None => ids.first().cloned().unwrap_or_else(|| current.to_owned()),
    }
}
