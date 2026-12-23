//! Live Query actions shared by key dispatch and the footer's hints.

use datazen_ui_api::{KeymapAction, NativeNewQueryShortcut, TabKind};
use rune::{Chord, ChordKey, ChordMod, KeyEvent, KeyPlatform, Tx};

use crate::{native_query_format::parse_format_chord, state_def::AppState, types::Section};

const NEW_QUERY: Chord = Chord::new(ChordKey::Char('n')).with(ChordMod::Primary);
const CLOSE_WINDOW: Chord = CLOSE_TAB.with(ChordMod::Shift);
const CLOSE_TAB: Chord = Chord::new(ChordKey::Char('w')).with(ChordMod::Primary);
const SAVE_QUERY_BINDING: &str = "Mod-s";

impl AppState {
    pub(crate) fn has_query_shortcut_context(&self) -> bool {
        self.active == Section::Workspace && self.session_open() && self.native_kv.is_none()
    }

    pub(crate) fn effective_native_new_query_shortcut(&self) -> Option<NativeNewQueryShortcut> {
        let selected = self.desktop.native_new_query_shortcut()?;
        let Some(chord) = parse_format_chord(selected.wire()) else {
            return Some(NativeNewQueryShortcut::ModN);
        };
        if selected != NativeNewQueryShortcut::ModN
            && self
                .desktop
                .native_format_shortcut()
                .as_deref()
                .and_then(parse_format_chord)
                .is_some_and(|format| chord.same_keys(&format, KeyPlatform::current()))
        {
            return Some(NativeNewQueryShortcut::ModN);
        }
        Some(selected)
    }

    pub(crate) fn native_editor_binding(&self, action: KeymapAction) -> Option<String> {
        if let Some(binding) = self.desktop.native_keymap_binding(action) {
            return Some(binding);
        }
        match action {
            KeymapAction::Execute => self
                .desktop
                .native_execute_shortcut()
                .map(|binding| binding.wire().to_owned()),
            KeymapAction::ExecuteAll if self.desktop.native_execute_shortcut().is_some() => {
                Some("Mod-Shift-Enter".to_owned())
            }
            KeymapAction::NewQuery => self
                .desktop
                .native_new_query_shortcut()
                .map(|binding| binding.wire().to_owned()),
            KeymapAction::CloseTab if self.desktop.native_new_query_shortcut().is_some() => {
                Some("Mod-w".to_owned())
            }
            KeymapAction::SaveQuery if self.desktop.native_new_query_shortcut().is_some() => {
                Some(SAVE_QUERY_BINDING.to_owned())
            }
            KeymapAction::FormatSql => self.desktop.native_format_shortcut(),
            _ => None,
        }
    }

    pub(crate) fn native_editor_chord(&self, action: KeymapAction) -> Option<Chord> {
        self.native_editor_binding(action)
            .as_deref()
            .and_then(parse_format_chord)
    }

    pub(crate) fn native_editor_shortcut_matches(
        &self,
        action: KeymapAction,
        event: &KeyEvent,
        tx: &Tx,
    ) -> bool {
        self.native_editor_chord(action)
            .is_some_and(|chord| chord.matches_tx(event, tx))
    }

    fn native_new_query_chord(&self) -> Chord {
        self.native_editor_chord(KeymapAction::NewQuery)
            .unwrap_or(NEW_QUERY)
    }

    /// Editor shortcut hints shown on the landing page before a session opens.
    pub(crate) fn landing_query_binding(&self, action: KeymapAction) -> Option<String> {
        match action {
            KeymapAction::NewQuery | KeymapAction::SaveQuery | KeymapAction::FormatSql => {
                self.native_editor_binding(action)
            }
            _ => self.native_home_query_binding(action),
        }
    }

    /// Wire values available to the current worksheet.
    pub(crate) fn native_home_query_binding(&self, action: KeymapAction) -> Option<String> {
        match action {
            KeymapAction::NewQuery if self.has_query_shortcut_context() => {
                self.native_editor_binding(action)
            }
            KeymapAction::SaveQuery if self.has_query_favorite_shortcut_context() => {
                self.native_editor_binding(action)
            }
            KeymapAction::FormatSql => self.native_editor_binding(action).filter(|value| {
                parse_format_chord(value).is_some_and(|chord| {
                    let platform = KeyPlatform::current();
                    !(self.has_query_shortcut_context()
                        && chord.same_keys(&self.native_new_query_chord(), platform)
                        || self.has_query_favorite_shortcut_context()
                            && self
                                .native_editor_chord(KeymapAction::SaveQuery)
                                .is_some_and(|save| chord.same_keys(&save, platform)))
                })
            }),
            _ => None,
        }
    }

    pub(crate) fn new_query_in_current_database(&mut self) -> bool {
        // Drivers with a single fixed database already route through the
        // current session. Where the live host has a database picker, pin the
        // current panel's database (or session default) at creation, just as
        // React handleNewQuery does. Don't copy a previous profile's scope.
        let mut target = None;
        if let Some(context) = self.desktop.native_query_database_context() {
            if self.desktop_connection.as_deref() != Some(context.current.connection_id.as_str()) {
                return false;
            }
            let mut current = context.current;
            if let Some(tab) = self.tabs.selected() {
                if tab.kind == TabKind::Query {
                    if let Some(active) = self
                        .query_database_targets
                        .get(&tab.id)
                        .filter(|active| active.connection_id == current.connection_id)
                    {
                        current.database.clone_from(&active.database);
                    }
                } else if let Some(bound) = self.selected_bound_table() {
                    if !self.bound_structure_is_current(bound) {
                        return false;
                    }
                    current.database.clone_from(&bound.database);
                } else if let Some(database) = self.unique_table_database(&tab.title) {
                    current.database = database.to_owned();
                }
            }
            if !context.choices.contains(&current.database) {
                return false;
            }
            target = Some(current);
        }
        let Some(tab) = self.open_query_tab("Query") else {
            return false;
        };
        if let Some(target) = target {
            self.query_database_targets.insert(tab, target);
        }
        true
    }

    fn unique_table_database(&self, table: &str) -> Option<&str> {
        // The current Native table tab only carries a bare name. Use a unique
        // catalog match, never guess the database for an ambiguous name.
        let mut databases = self
            .desktop_catalog
            .as_ref()?
            .databases
            .iter()
            .filter(|db| {
                db.schemas.iter().any(|schema| {
                    schema
                        .tables
                        .iter()
                        .chain(&schema.views)
                        .any(|name| name == table)
                })
            });
        let database = databases.next()?;
        databases.next().is_none().then_some(database.name.as_str())
    }
}

/// The stock Community Query canvas adds cursors with Alt+Shift+Up/Down.
pub(super) fn add_vertical_carets(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    use rune::Key;
    let down = match ev.key {
        Key::Up => false,
        Key::Down => true,
        _ => return false,
    };
    let chord = Chord::new(if down { ChordKey::Down } else { ChordKey::Up })
        .with(ChordMod::Alt)
        .with(ChordMod::Shift);
    if !chord.matches_tx(ev, tx) || !state.owns_query_document_shortcut(tx) {
        return false;
    }
    state.sql.add_query_vertical_carets(down);
    // The stock binding prevents fallback even at the document edge.
    true
}

pub(super) fn close_window(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if cfg!(target_arch = "wasm32") || !CLOSE_WINDOW.matches_tx(ev, tx) {
        return false;
    }
    if !state.format_before_tab_close(ev, tx) && !tx.key_repeat() {
        state.request_main_window_close(tx);
    }
    true
}

pub(super) fn new_query(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.has_query_shortcut_context() {
        return false; // Linux/Windows retain their existing New Connection fallback.
    }
    if !state.native_new_query_chord().matches_tx(ev, tx) {
        // In connected worksheets the old default must not fall through to
        // opening New Connection, even after a different chord was saved.
        return NEW_QUERY.matches_tx(ev, tx);
    }
    // In the SQL section, a temporarily unavailable Query command must not
    // accidentally open the File menu's different New Connection action.
    if !tx.key_repeat()
        && state.connect_loading.is_none()
        && !state.connection_dialog_open
        && !state.import_dialog_open
        && state.running_close_request.is_none()
        && state.query_database_picker_tab.is_none()
        && !state.native_object_search_is_current()
        && !state.navigator_value_search_is_current()
        && state.active_cell_preview().is_none()
        && state.sql.composition().is_none()
        && !crate::sql_editor::goto_line::holds_focus(state, tx)
        && state.new_query_in_current_database()
    {
        state.titlebar_menu.open_menu = None;
        state.theme_toggle_open = false;
        state.sql.focus();
        tx.focus("sql-editor-scroll", tx.by_keys());
    }
    true
}

/// React maps Execute All to the same `onExecute` callback as Execute. Keep
/// that action contract while resolving both bindings through the saved
/// Native preset and custom overrides.
pub(super) fn execute(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.has_query_shortcut_context()
        || !state.owns_query_execution_shortcut(tx)
        || !(state.native_editor_shortcut_matches(KeymapAction::Execute, ev, tx)
            || state.native_editor_shortcut_matches(KeymapAction::ExecuteAll, ev, tx))
    {
        return false;
    }
    if !tx.key_repeat() {
        state.request_query_run_ask(tx, crate::query_editor_tabs::execution_ask::Opener::Editor);
    }
    true
}

impl AppState {
    fn pristine_query_close_target(&self) -> Option<u32> {
        let tab = self.tabs.selected()?;
        let id = tab.id;
        if tab.kind != TabKind::Query
            || !self
                .query_editor_viewport()
                .is_some_and(|owner| owner.owns_current_query(self))
            || !self.has_query_shortcut_context()
            || self.connection_dialog_open
            || self.import_dialog_open
            || self.running_close_request.is_some()
            || self.query_database_picker_tab.is_some()
            || self.query_database_switch.busy()
            || self.query_review_pending()
            || self.native_object_search_is_current()
            || self.navigator_value_search_is_current()
            || self.active_cell_preview().is_some()
            || self.titlebar_menu.open_menu.is_some()
            || self.theme_toggle_open
            || self.native_query.is_some()
            || self.query_loading.is_some()
            || self.sql.has_completion()
            || !self.can_context_close_query_tab(id)
            || self.query_database_selection().is_some_and(|(tab, ctx)| {
                tab != id
                    || self
                        .desktop
                        .native_query_transaction_open(tab, &ctx.current)
            })
        {
            return None;
        }
        Some(id)
    }

    /// Potential support, not current keyboard ownership. Dispatch must still
    /// see the actual editor focus and let earlier handlers take first refusal.
    pub(crate) fn can_hint_pristine_query_close_when_focused(&self) -> bool {
        !crate::views::native_table_import::active(self)
            && !super::workspace_fallback_keys_blocked(self)
            && !self.database_row_er_foreground()
            && self.sql.goto_lease.is_none()
            && !self.result_focused
            && !self
                .native_editor_chord(KeymapAction::FormatSql)
                .zip(self.native_editor_chord(KeymapAction::CloseTab))
                .is_some_and(|(format, close)| format.same_keys(&close, KeyPlatform::current()))
            && self.pristine_query_close_target().is_some()
    }
}

/// Close only the foreground, unmodified live Query. Never lend this command
/// to another pane, a parked SQL document, or a database operation in flight.
pub(super) fn close_pristine_query(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.native_editor_shortcut_matches(KeymapAction::CloseTab, ev, tx)
        || !state.owns_query_document_shortcut(tx)
    {
        return false;
    }
    if tx.key_repeat() || state.format_before_tab_close(ev, tx) {
        return true;
    }
    if state.native_query_selected()
        && state.has_query_shortcut_context()
        && !state.sql.has_completion()
        && !state.query_review_pending()
        && !state.query_database_switch.busy()
        && state.query_database_picker_tab.is_none()
    {
        if let Some(id) = state.tabs.selected().map(|tab| tab.id) {
            // The dialog restores the focused editor input, whose key is
            // scoped inside the mounted editor.
            state.maybe_confirm_running_tab_close(id, None);
        }
        return true;
    }
    let Some(id) = state.pristine_query_close_target() else {
        return true;
    };
    close_tab_and_refocus(state, id, "sql-editor-scroll", tx);
    true
}

pub(super) fn close_clean_table(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !state.native_editor_shortcut_matches(KeymapAction::CloseTab, ev, tx) {
        return false;
    }
    // Honor the existing grid's ownership even when a modal or unfinished
    // edit denies close. Other focus keys may participate only if the Data
    // gate validates the exact active viewport.
    let target = crate::data_grid::clean_focused_table_close_target(state, tx);
    if target.is_none() && tx.focused() != Some("data-grid-scroll") {
        return false;
    }
    if tx.key_repeat()
        || state.connection_dialog_open
        || state.import_dialog_open
        || state.running_close_request.is_some()
        || state.titlebar_menu.open_menu.is_some()
        || state.theme_toggle_open
        || state.native_object_search_is_current()
        || state.navigator_value_search_is_current()
    {
        return true;
    }
    if let (Some(id), Some(opener)) = (target, tx.focused().map(str::to_owned)) {
        close_tab_and_refocus(state, id, &opener, tx);
    }
    true
}

fn close_tab_and_refocus(state: &mut AppState, id: u32, opener: &str, tx: &mut Tx) {
    state.close_tab_with_return_focus(id, opener.to_owned());
    // Closing can be declined by the same checked path as the tab's X.
    if state.tabs.tabs().iter().any(|open| open.id == id) {
        return;
    }
    if let Some(next) = state.tabs.selected() {
        tx.focus(format!("tab-{}", next.id), tx.by_keys());
    } else if state.navigator_value_search_session_generation.is_some() {
        tx.focus("home-quick-new-query", tx.by_keys());
    }
}
