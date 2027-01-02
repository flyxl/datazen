use rune::{Key, KeyEvent, Tx};

use super::DataGrid;

pub fn on_key(grid: &mut DataGrid, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if grid.editing {
        return false;
    }
    if ev.is_command('a') {
        grid.toggle_select_all_rows();
        return true;
    }
    if ev.is_command('c') {
        if grid.has_selection() {
            tx.copy(grid.copy_tsv());
        }
        return true;
    }
    let extend = ev.mods.shift;
    match ev.key {
        Key::Left => grid.nudge(0, -1, extend),
        Key::Right => grid.nudge(0, 1, extend),
        Key::Up => grid.nudge(-1, 0, extend),
        Key::Down => grid.nudge(1, 0, extend),
        Key::PageDown => grid.nudge(grid.rows as i32, 0, extend),
        Key::PageUp => grid.nudge(-(grid.rows as i32), 0, extend),
        Key::Home => grid.nudge(0, -(grid.cols as i32), extend),
        Key::End => grid.nudge(0, grid.cols as i32, extend),
        Key::Enter => grid.begin_edit(),
        Key::Escape if grid.has_selection() => grid.clear_selection(),
        _ => return false,
    }
    true
}

pub(super) fn begin_cell_edit(grid: &mut DataGrid, tx: &mut Tx) -> bool {
    grid.begin_edit();
    if !grid.is_editing() {
        return false;
    }
    tx.instant();
    let field = if super::temporal_edit::kind(grid, grid.focus()).is_some() {
        super::temporal_edit::INPUT
    } else {
        "grid-editor"
    };
    tx.focus(field, tx.by_keys());
    true
}

pub(crate) fn on_table_key(state: &mut crate::AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if super::detail::toggle_from_grid_space(state, ev, tx)
        || super::detail::grid_shortcut(state, ev, tx)
    {
        return true;
    }
    if state.selected_bound_table().is_some() && ev.is_command('c') {
        return true;
    }
    if ev.key == Key::Enter && state.selected_bound_view() && state.table.active.grid.has_selection() {
        state.table.active.grid.view_read_only_tip_until = Some(tx.clock() + 3.0);
        return true;
    }
    let projected = state.table.active.grid.is_projected();
    if projected
        && (state.table.active.grid.displayed_count() == 0
            || super::freeze::Owner::active_read_grid(state).is_none())
    {
        return false;
    }
    if ev.key == Key::Enter && !state.table.active.grid.is_editing() && state.table.active.grid.is_editable() {
        return begin_cell_edit(&mut state.table.active.grid, tx);
    }
    if !projected {
        return on_key(&mut state.table.active.grid, ev, tx);
    }
    let pinned = super::freeze::frozen_columns(state).unwrap_or(0);
    let gutter = if state
        .desktop
        .read_native_grid_row_numbers()
        .unwrap_or(datazen_ui_api::types::DEFAULT_GRID_ROW_NUMBERS)
    {
        super::GUTTER_W
    } else {
        0.0
    };
    let consumed = on_key(&mut state.table.active.grid, ev, tx);
    if consumed
        && matches!(
            ev.key,
            Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
        )
    {
        if let Some(x) = state.table.active.grid.projected_key_reveal(
            pinned,
            gutter,
            state.table.active.grid.table_viewport_width().get(),
            state.table.active.grid.scroll_x().get(),
        ) {
            tx.scroll_to_x("data-grid-scroll", x);
        }
    }
    consumed
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{el, Cx, Env, Key, Mods, Runtime};

    fn empty_view(_: &DataGrid, _: &mut Cx<DataGrid>) -> rune::El {
        el()
    }

    #[test]
    fn command_c_copies_only_the_selected_grid_range_to_the_memory_clipboard() {
        let mut grid = DataGrid::synthetic_fixture();
        grid.select(0, 0);
        let clipboard = rune::clipboard::memory();
        let mut runtime = Runtime::new(grid, empty_view, (200.0, 120.0), Env::new(false, 1.0));
        runtime.use_clipboard(&clipboard);
        runtime.frame(0.0);

        let event = KeyEvent {
            key: Key::Command('c'),
            mods: Mods::default(),
        };
        let mut handled = false;
        runtime.update(|grid, tx| {
            handled = on_key(grid, &event, tx);
        });
        runtime.frame(0.0);

        assert!(handled);
        assert_eq!(
            clipboard.text().as_deref().map(String::as_str),
            Some("r0c0")
        );
    }
}
