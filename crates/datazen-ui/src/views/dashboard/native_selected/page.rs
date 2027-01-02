//! Compose one admitted exact board readback and its visible overlays.
use super::*;

use super::expanded_view::{expanded_chart, expanded_retained};

pub(in crate::views) fn page(
    state: &AppState,
    readback: Option<NativeDashboardReadback>,
    theme: tok::Theme,
    dark: bool,
    body_overlays: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    let mut page = crate::ui::layout::pane("dashboards-page").fill(k.c.page);
    let boards = match state.desktop.list_native_dashboard_boards() {
        Ok(boards) => boards,
        Err(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-list-error",
                "dashboard.nativeCatalogError",
                true,
            ))
        }
    };
    let selected_id = state.native_dashboard_selection.selected_id(&boards);
    page = page
        .child(tabs::board_tabs(
            boards.iter().map(|board| (board.id.as_str(), board.name.as_str())),
            selected_id,
            new_board_action(state, k, &boards),
            AppState::activate_elected_dashboard_tab,
            k,
        ))
        .children(super::super::native_delete::notice(state, k))
        .children(
            state
                .native_dashboard_selection
                .new_board_notice
                .map(|feedback| {
                    notice(
                        k,
                        "dashboard-exact-new-panel-feedback",
                        feedback.message(),
                        true,
                    )
                    .w_full()
                    .shrink()
                    .px(12.0)
                    .py(6.0)
                }),
        );
    let Some(id) = selected_id else {
        return page.child(notice(
            k,
            "dashboard-exact-no-boards",
            "dashboard.emptyBoards",
            false,
        ));
    };
    let selected = readback
        .filter(|readback| readback.board.id == id)
        .map_or_else(|| state.desktop.read_native_dashboard(id), |readback| Ok(Some(readback)));
    let readback = match selected {
        Ok(Some(readback)) if readback.board.id == id => readback,
        Ok(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-board-missing",
                "dashboard.nativeBoardMissing",
                true,
            ))
        }
        Err(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-board-error",
                "dashboard.nativeCatalogError",
                true,
            ))
        }
    };
    page = page
        .child(
            crate::views::dashboards_workflows::report_toolbar(
                state,
                &readback.board,
                readback.widgets.len(),
                k,
                dark,
            )
            .children(super::super::native_delete::action(
                state,
                k,
                &readback.board,
                None,
            )),
        )
        .children(super::super::native_rename::notice(state, &readback.board, k))
        .children(super::super::native_widget_edit::notice(
            state,
            &readback.board.id,
            k,
        ));
    let mut retained_ready = None;
    let mut expanded_has_terminal = false;
    let mut report = crate::ui::layout::pane("dashboard-exact-selected")
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec::default());
    report.push_if(readback.widgets.is_empty(), || {
        notice(
            k,
            "dashboard-exact-empty",
            "dashboard.nativeNoWidget",
            false,
        )
    });
    let board = &readback.board.id;
    let basic_add = basic_report_add_available(state, board);
    let stock_add = state.desktop.supports_native_dashboard_sql_add() && !basic_add;
    let add_report =
        super::super::native_widget_edit::add_report(state, board, k, stock_add).or_else(|| {
            basic_add.then(|| {
                let selected = board.clone();
                let activate =
                    move |s: &mut AppState, _tx: &mut Tx| s.open_selected_basic_report(&selected);
                let button =
                    crate::ui::button::regular(t("dashboard.newWidget"), ButtonVariant::Ghost)
                        .disabled(state.dashboard_report_open);
                col()
                    .w_full()
                    .min_h(180.0)
                    .center()
                    .border(1.0, k.c.border_base)
                    .child(crate::ui::button::activated(
                        button,
                        k,
                        BASIC_REPORT_ADD,
                        activate,
                    ))
            })
        });
    if (basic_add || stock_add) && !state.dashboard_report_open {
        if let Some(error) = &state.widget_error {
            page = page.child(text(error.clone()).role("alert").wrap().px(12.0).py(6.0));
        }
    }
    if !readback.widgets.is_empty() || add_report.is_some() {
        report = report.child(super::super::native_widget_layout::board_grid(
            &readback.widgets,
            |widget| widget.layout,
            |widget, index| {
                let (widget_tile, retained, terminal) =
                    tile(state, &readback.board, widget, theme, dark, k);
                if matches!(
                    &state.native_dashboard_selection.expanded,
                    Some(Expansion::Retained(open)) if open.matches_tile(&readback.board.id, widget)
                ) {
                    retained_ready = retained;
                    expanded_has_terminal = terminal;
                }
                widget_tile.child(super::super::native_widget_layout::controls(
                    &readback.board.id, &readback.widgets, widget, index, k,
                ))
            },
            add_report,
        ));
    }
    let page = page.child(report);
    let expanded = state
        .native_dashboard_selection
        .expanded
        .as_ref()
        .and_then(|expansion| {
            match expansion {
                Expansion::Legacy(chart) => {
                    if !chart.has_current_bars(state) {
                        return None;
                    }
                    let widget = readback
                        .widgets
                        .iter()
                        .find(|widget| chart.matches_widget(id, widget))?;
                    Some(expanded_chart(state, chart, &widget.title, theme, k))
                }
                Expansion::Retained(open) => {
                    let widget = readback
                        .widgets
                        .iter()
                        .find(|widget| open.matches_tile(id, widget))?;
                    // Use only normal tile readback, never issue a separate capture
                    // request from the expansion callback, view, or poll. The chart
                    // API has no native capture revision to detect identical replacement.
                    if expanded_has_terminal {
                        return None;
                    }
                    Some(expanded_retained(
                        open,
                        &widget.title,
                        retained_ready.as_ref() == Some(&open.body),
                        dark,
                        k,
                    ))
                }
            }
        });
    let history =
        super::super::native_query_history::overlay(state, &readback.board.id, &readback.widgets, dark, k);
    let edit =
        super::super::native_widget_edit::overlay(state, &readback.board.id, dark, k, body_overlays);
    // The same selected readback authorizes Expand; just place the resulting
    // modal in the Dashboard body layer. Drawers still belong to this page.
    body_overlays.extend(expanded);
    super::super::native_basic_sql_draft::overlay(state, id, dark, body_overlays);
    super::super::native_stock_create::overlay(state, dark, body_overlays);
    super::super::native_integer_tile::overlay(state, id, &readback.widgets, dark, body_overlays);
    let workflow_history = super::super::native_workflow_widget::overlay(
        state,
        &readback.board.id,
        &readback.widgets,
        dark,
        k,
        body_overlays,
    );
    page.children(history)
        .children(edit)
        .children(workflow_history)
}
