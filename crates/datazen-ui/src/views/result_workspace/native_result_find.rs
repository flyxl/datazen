// React-style local filtering over the active, retained statement.
use std::rc::Rc;

use rune::{icon, El, Key, KeyEvent, Tx};

use crate::data_grid::DataGrid;
use crate::i18n::t;
use crate::icons::ICON_SEARCH;
use crate::state_def::AppState;
use crate::types::{ResultView, Section};
use crate::ui::kit::kit;

use super::result_find_bar::{
    self, FindAction, FindHostPort, ResultFindBarVm, CLOSE_KEY, COLUMN_KEY, MATCH_CASE_KEY,
    NEEDLE_KEY as INPUT, OPERATOR_KEY, REPLACEMENT_KEY,
};
use super::result_table_view::cells::{apply_replacement, replace_plan};

const TOGGLE: &str = "result-find-toggle";

impl AppState {
    fn native_result_find_scope(&self) -> Option<(u32, u32)> {
        if self.active != Section::Workspace || self.effective_result_view() != ResultView::Table {
            return None;
        }
        let query = self.tabs.selected_query()?;
        let tab = self.results.selected()?;
        self.results
            .grid
            .as_ref()
            .filter(|grid| !grid.is_editable() && tab.error_key.is_none())
            .map(|_| (query.id, tab.id))
    }

    pub(crate) fn native_result_find_open(&self) -> bool {
        self.results.find.owner.is_some()
            && self.native_result_find_scope() == self.results.find.owner
    }
}

pub(crate) fn open(state: &mut AppState, tx: &mut Tx) {
    let Some(scope) = state.native_result_find_scope() else {
        return;
    };
    state.results.reset_find();
    state.results.find.owner = Some(scope);
    state.results.focused = false;
    state.sql.completion_close();
    state.sql.focused = false;
    tx.instant();
    tx.scroll_to_y(
        crate::ui::scrollbars::target_key("result-data-grid-scroll"),
        0.0,
    );
    tx.focus(INPUT, tx.by_keys());
}

fn close(state: &mut AppState, tx: &mut Tx) {
    if !state.native_result_find_open() {
        return;
    }
    state.results.reset_find();
    state.results.focused = false;
    state.sql.focus();
    tx.instant();
    tx.scroll_to_y(
        crate::ui::scrollbars::target_key("result-data-grid-scroll"),
        0.0,
    );
    tx.focus("sql-editor-scroll", tx.by_keys());
}

pub(crate) fn escape_if_focused(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape
        && state.native_result_find_open()
        && matches!(
            tx.focused(),
            Some(
                INPUT
                    | TOGGLE
                    | COLUMN_KEY
                    | OPERATOR_KEY
                    | MATCH_CASE_KEY
                    | CLOSE_KEY
                    | REPLACEMENT_KEY
            )
        )
    {
        close(state, tx);
        true
    } else {
        false
    }
}

pub(crate) fn toggle(state: &AppState, dark: bool) -> Option<El> {
    state.native_result_find_scope()?;
    let k = kit(dark);
    Some(
        crate::ui::button::action(TOGGLE, t("resultFind.open"))
            .h(24.0)
            .px(8.0)
            .gap(4.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .expanded(state.native_result_find_open())
            .child(icon(&ICON_SEARCH, 14.0).color(k.c.text_faint))
            .child(crate::ui::typography::faint_caption(
                k,
                t("resultFind.openLabel"),
            ))
            .on_press(|state: &mut AppState, tx: &mut rune::Tx| {
                if state.native_result_find_open() {
                    close(state, tx)
                } else {
                    open(state, tx)
                }
            }),
    )
}

pub(crate) fn panel(
    state: &AppState,
    grid: &DataGrid,
    dark: bool,
    layer: &mut Vec<El>,
) -> Option<El> {
    if !state.native_result_find_open() {
        return None;
    }
    let can_replace = state.query_result_writable();
    let vm = ResultFindBarVm {
        columns: (0..grid.cols)
            .filter_map(|col| grid.column_name(col).map(str::to_owned))
            .collect(),
        query: state.results.find.query.clone(),
        matched_rows: grid.rows as usize,
        total_rows: grid.total_rows() as usize,
        can_replace,
        replacement: state.results.find.replacement.text.clone(),
        plan: replace_plan(state, grid),
        replace_reason: Some(
            t(
                if can_replace || state.desktop.read_native_safe_mode() == Ok(false) {
                    "resultFind.notWritable"
                } else {
                    "resultFind.safeMode"
                },
            )
            .into(),
        ),
        column_open: state.results.find.column_open,
        operator_open: state.results.find.operator_open,
        ..Default::default()
    };
    Some(result_find_bar::build_with_input(
        &vm,
        dark,
        &FindHostPort {
            needle_edit: Some(Rc::new(|state: &mut AppState| {
                &mut state.results.find.input
            })),
            replacement_edit: Some(Rc::new(|state: &mut AppState| {
                &mut state.results.find.replacement
            })),
            on_action: Some(Rc::new(action)),
        },
        &state.results.find.input,
        Some(&state.results.find.replacement),
        close,
        Some(layer),
    ))
}

fn action(state: &mut AppState, action: FindAction, tx: &mut Tx) {
    if !state.native_result_find_open() {
        return;
    }
    if let FindAction::ReplaceNext { item } = action {
        apply_replacement(state, item);
        return;
    }
    if action == FindAction::ReplaceAll {
        if let Some(grid) = &state.results.grid {
            for item in replace_plan(state, grid) {
                apply_replacement(state, item);
            }
        }
        return;
    }
    let query = &mut state.results.find.query;
    match action {
        FindAction::SetNeedle(needle) => query.needle = needle,
        FindAction::SetReplacement(_) => return,
        FindAction::SetColumn(column) => {
            query.column = column;
            state.results.find.column_open = false;
        }
        FindAction::SetOperator(operator) => {
            query.operator = operator;
            state.results.find.operator_open = false;
        }
        FindAction::ToggleMatchCase => query.match_case = !query.match_case,
        FindAction::ToggleColumnOptions => {
            state.results.find.column_open = !state.results.find.column_open;
            state.results.find.operator_open = false;
            return;
        }
        FindAction::ToggleOperatorOptions => {
            state.results.find.operator_open = !state.results.find.operator_open;
            state.results.find.column_open = false;
            return;
        }
        _ => return,
    }
    if let Some(tab) = state.results.selected_mut() {
        tab.result_edits.dismiss();
    }
    if let Some(grid) = state.results.grid.as_mut() {
        grid.set_result_row_filter(&state.results.find.query);
    }
    tx.scroll_to_y(
        crate::ui::scrollbars::target_key("result-data-grid-scroll"),
        0.0,
    );
}
