//! View functions for the DataZen Rune UI.

use super::dashboard::{
    native_delete,
    native_selected::{self, DashboardRoute},
};
use crate::ui::prelude::*;

use crate::icons::{ICON_DASHBOARDS, ICON_PLUS, ICON_REFRESH};
use crate::schema_workflows_state::LEGACY_DASHBOARD_READ_FAILED;
use crate::state_def::{AppState, WidgetBarsState};
use crate::types::Section;
use datazen_ui_api::{DashboardWidget, DESKTOP_NOT_IMPLEMENTED};
use rune::tok::{self, type_};
use rune::Color;

use crate::ui::palette;
use rune::ScrollSpec;

#[cfg(test)]
mod chart_tests;

// The workflows section arms in `views/workspace.rs` route to the page
// port (`views/workflow/workflow_page.rs`, T145) — the lite inline editor
// this module carried until that swap is retired with it.
#[path = "dashboards_workflows/layout.rs"]
mod layout;

/// The dashboards page: the widget list. An empty list has its own state.
pub fn dashboards_page(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    body_overlays: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    if state.desktop.dashboard_read_only() {
        return native_selected::recorded::page(state, k, dark);
    }
    let mut page = crate::ui::layout::pane("dashboards-page").fill(k.c.page);
    let (board, snapshot) = match state.dashboard_route() {
        DashboardRoute::Exact(readback) => {
            return native_selected::page(state, readback, theme, dark, body_overlays)
        }
        DashboardRoute::FirstBoard => return page.child(first_board_view(state, k)),
        DashboardRoute::DefaultReport(readback) => (Some(readback.board), Some(readback.widgets)),
        DashboardRoute::EarlierAdapter(board) => (board, None),
        DashboardRoute::Error(error) => {
            return page.child(dashboard_read_error("dashboard-board-error", error, k))
        }
    };
    let native = board.is_some();
    let widgets = if let Some(board) = &board {
        let new_panel = state
            .desktop
            .list_native_dashboard_boards()
            .ok()
            .and_then(|boards| {
                super::dashboard::native_selected::new_board_action(state, k, &boards)
            });
        page = page.child(selected_board_marker(board.clone(), k, new_panel));
        // Only a genuinely unsupported older adapter needs its flat list.
        let widgets = if snapshot.is_some() {
            Vec::new()
        } else {
            match state.desktop.dashboard_widgets() {
                Ok(widgets) => widgets,
                Err(error) => {
                    return page.child(dashboard_read_error("dashboard-report-read-error", error, k))
                }
            }
        };
        let count = snapshot.as_ref().map_or(widgets.len(), Vec::len);
        page = page
            .child(
                native_report_toolbar(state, board, count, k, dark)
                    .children(native_delete::action(state, k, board, None)),
            )
            .children(super::dashboard::native_rename::notice(state, board, k));
        page = page.children(native_delete::notice(state, k));
        widgets
    } else {
        match state.read_legacy_dashboard_widgets() {
            Ok(widgets) => widgets,
            Err(error) => {
                page.push_if(
                    [&state.widget_title, &state.widget_query]
                        .iter()
                        .any(|draft| !draft.text.is_empty() || draft.preedit().is_some()),
                    || widget_form(state, k, dark, false, false),
                );
                return page.child(dashboard_read_error(
                    "dashboard-report-read-error",
                    error,
                    k,
                ));
            }
        }
    };
    let basic = state.basic_dashboard_sql_draft.is_some();
    let typed = state.dashboard_sql_add.is_some() || basic;
    if basic {
        if let Some(board) = &board {
            super::dashboard::native_basic_sql_draft::overlay(
                state,
                &board.id,
                dark,
                body_overlays,
            );
        }
    } else if typed {
        super::dashboard::native_stock_create::overlay(state, dark, body_overlays);
    }
    if !native || state.dashboard_report_open && !typed && !state.stock_sql_prepare_failed {
        let active_session = !native || state.desktop.native_dashboard_report_session_open();
        page = page.child(widget_form(state, k, dark, native, active_session));
        if !active_session {
            page = page.child(
                k.muted_text(t("dashboard.reportNeedsConnection"), k.ty.text_xsmall)
                    .key("dashboard-report-needs-connection")
                    .role("status")
                    .w_full()
                    .shrink()
                    .px(16.0)
                    .py(8.0)
                    .wrap(),
            );
        }
    }
    if state.stock_sql_prepare_failed {
        let mut actions = row().w_full().center_y().gap(8.).px(16.).py(8.);
        if native && !state.desktop.native_dashboard_report_session_open() {
            actions = actions.child(
                Button::new(t("hub.choose"))
                    .on_press(|s: &mut AppState| {
                        s.cancel_native_dashboard_report();
                        s.select_databases();
                    })
                    .build_keyed(k, "dashboard-choose-connection"),
            );
        }
        page = page.child(
            actions.child(
                Button::new(t("common.cancel"))
                    .on_press(|s: &mut AppState| s.cancel_native_dashboard_report())
                    .build_keyed(k, "dashboard-report-prepare-cancel"),
            ),
        );
    }
    if let Some(error) = state
        .widget_error
        .as_ref()
        .filter(|_| !typed && (!native || state.dashboard_report_open))
    {
        page = page.child(
            k.error_text(dashboard_backend_error(error), k.ty.text_xsmall)
                .key("widget-form-error")
                .w_full()
                .shrink()
                .px(16.0)
                .py(8.0)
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
        let history = snapshot.as_deref().and_then(|identities| {
            super::dashboard::native_query_history::overlay(state, &board.id, identities, dark, k)
        });
        return page
            .child(layout::native_report_grid(state, board, &widgets, snapshot.as_deref(), theme, k))
            .children(history);
    }
    if widgets.is_empty() {
        // The demo's original widget-empty treatment.
        return page.child(
            crate::ui::layout::pane("dashboard-empty")
                .center()
                .gap(12.0)
                .px(16.0)
                .child(
                    icon(&ICON_DASHBOARDS, 40.0)
                        .key("dashboard-empty-icon")
                        .color(k.alpha(k.c.text_faint, 0.40)),
                )
                .child(
                    k.faint_text(t("dashboard.empty"), k.ty.body)
                        .key("dashboard-empty-message")
                        .align(rune::Align::Center)
                        .wrap(),
                ),
        );
    }
    let mut list = crate::ui::layout::pane("dashboard-widget-list")
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec::default());
    for widget in &widgets {
        let caption = format!("#{} · {} · {}", widget.id, widget.title, widget.kind);
        list = list.child(layout::report_tile(
            state, (widget.id, caption), theme, k, false, None, None,
        ));
    }
    page.child(list)
}

/// CSS auto-fill geometry through the existing Native equal-column layout.
pub(super) fn dashboard_column_geometry(available: Option<f32>) -> (usize, f32) {
    const GAP: f32 = 12.0;
    const MIN: f32 = 420.0;
    let available = available
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(MIN);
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

fn dashboard_backend_error(error: &str) -> &str {
    match error {
        DESKTOP_NOT_IMPLEMENTED => t("dashboard.backendUnavailable"),
        LEGACY_DASHBOARD_READ_FAILED => t(LEGACY_DASHBOARD_READ_FAILED),
        _ => error,
    }
}

fn dashboard_read_error(key: &str, error: String, k: &rune_kit::Kit) -> El {
    col().w_full().grow(1.0).center().padding(16.0).child(
        text(dashboard_backend_error(&error))
            .key(key)
            .role("alert")
            .color(k.c.danger.fg)
            .wrap(),
    )
}

fn selected_board_marker(
    board: datazen_ui_api::NativeDashboardBoard,
    k: &rune_kit::Kit,
    new_panel: Option<El>,
) -> El {
    // Keep the legacy report route's 33pt selected-board frame while exposing
    // the same guarded New Panel action as the exact multi-board route.
    let marker = crate::ui::layout::full_row("dashboard-selected-board")
        .h(33.0)
        .shrink()
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            col()
                .key(format!("dashboard-selected-board-{}", board.id))
                .h(32.0)
                .max_w(145.0)
                .shrink()
                .fill(k.c.page)
                .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
                .child(
                    row().h(30.0).px(12.0).center_y().child(
                        typography::strong_caption(k, board.name)
                            .key("dashboard-selected-board-title")
                            .max_w(120.0)
                            .truncate(),
                    ),
                )
                .child(
                    row()
                        .key("dashboard-selected-board-indicator")
                        .pin(Some(0.0), None, Some(0.0), Some(0.0))
                        .h(2.0)
                        .fill(k.c.bg_accent),
                ),
        );
    if let Some(new_panel) = new_panel {
        marker
            .child(row().flex_width().a11y_hidden())
            .child(new_panel)
    } else {
        marker
    }
}

pub(super) fn report_toolbar(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    count: usize,
    k: &rune_kit::Kit,
    dark: bool,
) -> El {
    report_toolbar_layout(super::dashboard::native_rename::title(state, board, k, dark), count, k)
}

pub(super) fn report_toolbar_layout(title: El, count: usize, k: &rune_kit::Kit) -> El {
    // React's existing report toolbar is 28pt controls + 6pt vertical insets
    // + 1pt bottom edge. Keep real count/actions in that space, not filler.
    crate::ui::layout::full_row("dashboard-report-actions")
        .h(41.0)
        .shrink()
        .px(12.0)
        .gap(4.0)
        .center_y()
        .fill(k.c.page)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(title)
        .child(
            k.muted_text(
                t("dashboard.widgetCount").replace("{count}", &count.to_string()),
                k.ty.text_xsmall_medium,
            )
            .key("dashboard-report-count")
            .role("status")
            .truncate(),
        )
        .child(row().flex_width().a11y_hidden())
}

fn native_report_toolbar(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    count: usize,
    k: &rune_kit::Kit,
    dark: bool,
) -> El {
    if state.desktop.supports_native_legacy_dashboard_report() {
        return report_toolbar(state, board, count, k, dark);
    }
    let mut refresh =
        button::large(t("dashboard.refreshAll"), ButtonVariant::Ghost).icon(&ICON_REFRESH);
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
    button::large(t("dashboard.refreshWidget"), ButtonVariant::Ghost)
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
    let tile = super::dashboard::dashboard_panel::add_widget_control(k, width)
        .on_press(open)
        .min_w(0.0)
        .h(super::dashboard::dashboard_panel::DASHBOARD_CARD_MIN_H);
    crate::ui::dialog::focused_enter(tile, "dashboard-add-widget".into(), open)
}

fn inline_report_active(s: &AppState) -> bool {
    s.active == Section::Dashboards
        && s.dashboard_report_open
        && s.basic_dashboard_sql_draft.is_none()
        && s.dashboard_sql_add.is_none()
        && !s.stock_sql_prepare_failed
        && !s.uses_exact_dashboard_route()
}

fn cancel_inline_report(s: &mut AppState, tx: &mut Tx) {
    if inline_report_active(s) {
        s.cancel_native_dashboard_report();
        tx.return_focus("dashboard-add-widget", tx.by_keys() || tx.focus_visible());
    }
}

fn inline_field_escape(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != rune::Key::Escape
        || ev.mods != rune::Mods::default()
        || !inline_report_active(s)
        || !tx.by_keys()
        || s.widget_title.preedit().is_some()
        || s.widget_query.preedit().is_some()
    {
        return false;
    }
    if !tx.key_repeat() {
        cancel_inline_report(s, tx);
    }
    true
}

fn widget_form(
    state: &AppState,
    k: &rune_kit::Kit,
    dark: bool,
    native: bool,
    active_session: bool,
) -> El {
    let title = TextField::standard("widget-title-input", &state.widget_title)
        .width(164.0)
        .shrink()
        .pad_x(8.0)
        .placeholder(t("dashboard.widgetTitlePlaceholder"))
        .label(t("dashboard.widgetTitle"))
        .on_edit(|state: &mut AppState| &mut state.widget_title)
        .on_key(inline_field_escape)
        .build(dark);
    let query = TextField::standard("widget-query-input", &state.widget_query)
        .width(280.0)
        .shrink()
        .pad_x(8.0)
        .placeholder(t("dashboard.sql"))
        .label(t("dashboard.sql"))
        .on_edit(|state: &mut AppState| &mut state.widget_query)
        .on_key(inline_field_escape)
        .build(dark);
    let label = t("common.save");
    let mut save = row()
        .key("widget-save")
        .h(28.0)
        .px(12.0)
        .gap(4.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if active_session {
            k.c.bg_accent
        } else {
            k.c.surface_weak
        })
        .role("button")
        .label(label)
        .child(
            icon(&ICON_PLUS, 14.0)
                .color(if active_session {
                    k.c.submit_icon
                } else {
                    k.c.text_faint
                })
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(k.ty.text_xsmall_medium)
                .color(if active_session {
                    k.c.submit_fg
                } else {
                    k.c.text_faint
                })
                .a11y_hidden(),
        );
    if active_session {
        save = save
            .hover(k.alpha(k.c.submit_hover, 0.8))
            .focus_ring(2.0, 2.5, k.c.border_focus)
            .focusable(true)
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
    let form = crate::ui::layout::full_row("widget-form")
        .shrink()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .items_center()
        .flex_wrap()
        .fill(k.c.surface_weak)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(title)
        .child(query)
        .child(save);
    if native {
        let cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
        form.child(button::activated(
            cancel,
            k,
            "widget-cancel",
            cancel_inline_report,
        ))
    } else {
        form.children(active_session.then(|| widget_refresh(k)))
    }
}

fn first_board_view(state: &AppState, k: &rune_kit::Kit) -> El {
    let label = t("dashboard.createFirstBoard");
    let board_name = t("dashboard.defaultName").to_owned();
    let mut hero = crate::ui::layout::pane("dashboard-empty-boards")
        .center()
        .gap(12.0)
        .px(16.0)
        .child(icon(&ICON_DASHBOARDS, 40.0).color(k.alpha(k.c.text_faint, 0.4)))
        .child(
            k.faint_text(t("dashboard.emptyBoards"), k.ty.body)
                .align(rune::Align::Center)
                .wrap(),
        )
        .child(
            crate::ui::button::action("dashboard-create-first", label)
                .h(28.0)
                .px(8.0)
                .gap(4.0)
                .center()
                .radius(crate::ui::BUTTON_RADIUS)
                .fill(k.c.bg_accent)
                .hover(k.alpha(k.c.submit_hover, 0.8))
                .focus_ring(2.0, 2.5, k.c.border_focus)
                .child(icon(&ICON_PLUS, 14.0).color(k.c.submit_icon).a11y_hidden())
                .child(styled_text(label, k.ty.text_xsmall_medium, k.c.submit_fg).a11y_hidden())
                .on_press(move |state: &mut AppState| state.create_first_dashboard(&board_name)),
        );
    hero.push_some(state.dashboard_create_error.as_ref(), |error| {
        text(error.clone())
            .key("dashboard-create-error")
            .color(k.c.danger.fg)
            .wrap()
    });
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
    fn manual_reports_hide_previous_data_until_the_read_succeeds() {
        use super::{report_bars, WidgetBarsState};
        let mut entry = WidgetBarsState {
            generation: 2,
            bars: Some(vec![("cached".to_owned(), 7)]),
            loading: true,
            error: Some("driver error".into()),
        };
        with_language(BuiltinLanguage::SimplifiedChinese, || {
            assert_eq!(report_bars(None), Err("刷新即可加载报表数据。"));
            assert_eq!(report_bars(Some(&entry)), Err("正在读取报表…"));
            entry.loading = false;
            assert_eq!(report_bars(Some(&entry)), Err("driver error"));
            entry.error = None;
            assert_eq!(
                report_bars(Some(&entry)).ok(),
                entry.bars.as_deref().map(|bars| (2, bars))
            );
            entry.bars = Some(Vec::new());
            assert_eq!(report_bars(Some(&entry)), Ok((2, [].as_slice())));
            entry.bars = None;
            assert_eq!(report_bars(Some(&entry)), report_bars(None));
        });
        with_language(BuiltinLanguage::English, || {
            assert_eq!(
                report_bars(Some(&entry)),
                Err("Refresh to load the report data.")
            );
        });
    }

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
            for (wire, _) in cases {
                let en = if wire == cases[0].0 {
                    "This report has no saved SQL connection. Open the intended connection and save a new report."
                } else {
                    wire
                };
                assert_eq!(legacy_basic_report_error(wire), en);
            }
        });
        with_language(BuiltinLanguage::SimplifiedChinese, || {
            for (en, zh) in cases {
                assert_eq!(legacy_basic_report_error(en), zh);
            }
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
pub(super) fn scheduled_report_chart(
    state: &AppState,
    board: &str,
    widget: &datazen_ui_api::NativeDashboardWidgetIdentity,
    native_id: u64,
    theme: tok::Theme,
    k: &rune_kit::Kit,
) -> Option<El> {
    use datazen_ui_api::NativeDashboardQueryRunStatus as Status;
    let run = state.desktop.latest_native_dashboard_scheduled_run(
        board,
        &widget.id,
        &widget.workflow_id,
    )?;
    let body = match run.summary.status {
        Status::SqlError => text(t("dashboard.runError"))
            .role("status")
            .color(k.c.danger.fg),
        Status::Timeout => text(t("dashboard.runTimeout"))
            .role("status")
            .color(k.c.danger.fg),
        Status::Succeeded => {
            let bars: Vec<_> = run
                .table
                .rows
                .iter()
                .filter_map(|row| {
                    let label = row.first()?;
                    let label = label
                        .as_str()
                        .map_or_else(|| label.to_string(), str::to_owned);
                    let value = row.get(1)?;
                    let value = value
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .or_else(|| value.as_str()?.trim().parse().ok())
                        .unwrap_or(0);
                    Some((label, value))
                })
                .collect();
            render_bars(
                &bars,
                native_id,
                format_args!("scheduled-{}", run.summary.run_id),
                theme,
                120.0,
            )
        }
    };
    Some(
        crate::ui::layout::full_column("dashboard-scheduled-result")
            .children(run.alert_fired.then(|| report_alert_badge(k.c.text_base)))
            .child(body),
    )
}

pub fn bar_chart(state: &AppState, id: u64, theme: tok::Theme) -> El {
    let chart = bar_chart_sized(state, id, theme, 120.0);
    if state.widget_bars.get(&id).is_some_and(|result| {
        !result.loading
            && state
                .desktop
                .native_dashboard_bar_alert_fired(id, result.generation)
    }) {
        col()
            .w_full()
            .child(report_alert_badge(theme.text_secondary))
            .child(chart)
    } else {
        chart
    }
}

pub(super) fn report_alert_badge(color: Color) -> El {
    row()
        .key("dashboard-report-alert-fired")
        .role("status")
        .shrink()
        .gap(4.0)
        .center_y()
        .child(icon(&crate::icons::ICON_ALERT_TRIANGLE, 14.0).color(color))
        .child(styled_text(t("dashboard.alertFired"), type_::LABEL, color))
}

pub(super) fn bar_chart_sized(
    state: &AppState,
    id: u64,
    theme: tok::Theme,
    chart_height: f32,
) -> El {
    let notice = match report_bars(state.widget_bars.get(&id)) {
        Ok((generation, bars)) => {
            return render_bars(bars, id, format_args!("manual-{generation}"), theme, chart_height)
        }
        Err(notice) => notice,
    };
    row()
        .key(format!("widget-chart-notice-{id}"))
        .role("status")
        .w_full()
        .h(120.0)
        .px(8.0)
        .center_y()
        .child(
            styled_text(notice, type_::LABEL, theme.text_secondary)
                .w_full()
                .wrap(),
        )
}

// A pending or failed read can still hold the previous result.
fn report_bars(entry: Option<&WidgetBarsState>) -> Result<(u32, &[(String, u32)]), &str> {
    match entry {
        Some(WidgetBarsState { loading: true, .. }) => Err(t("dashboard.legacyReportBusy")),
        Some(WidgetBarsState {
            error: Some(error), ..
        }) => Err(dashboard_backend_error(legacy_basic_report_error(error))),
        Some(WidgetBarsState {
            generation,
            bars: Some(bars),
            ..
        }) => Ok((*generation, bars)),
        _ => Err(t("dashboard.legacyReportNotLoaded")),
    }
}

fn render_bars(
    bars: &[(String, u32)],
    id: u64,
    revision: std::fmt::Arguments<'_>,
    theme: tok::Theme,
    chart_height: f32,
) -> El {
    let max = bars
        .iter()
        .map(|(_, value)| *value)
        .max()
        .unwrap_or(0)
        .max(1);
    // Labels are display data, not row identity. An ordinal only identifies
    // a row within this immutable report, never a row across runs.
    let frame = format!("{id}-{revision}");
    let columns = bars.iter().enumerate().map(|(row_index, (label, value))| {
        let height = if *value == 0 {
            2.0
        } else {
            12.0 + (*value as f32 / max as f32) * (chart_height - 36.0)
        };
        let block = row()
            .key(format!("widget-block-{frame}-{row_index}"))
            .w(30.0)
            .h(height)
            .radius(3.0)
            .fill(palette::chart_bar_accent(false));
        col()
            .key(format!("widget-bar-{frame}-{row_index}"))
            .items_center()
            .gap(4.0)
            .child(block)
            .child(typography::secondary_label(
                theme,
                format!("{label} {value}"),
            ))
    });
    crate::ui::layout::flexible_row(format!("widget-chart-{id}"))
        .h(chart_height)
        .scroll_x()
        .child(row().items_end().gap(8.0).children(columns))
}

/// The tools page: one switcher, three tools. Sync, compare, transfer.
pub fn workflow_yaml(name: &str, steps: &[String]) -> String {
    let mut out = format!("name: {name}\nsteps:\n");
    for step in steps {
        out.push_str(&format!("  - {step}\n"));
    }
    out
}
