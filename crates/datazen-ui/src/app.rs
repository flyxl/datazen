//! Root view and application bootstrap.
//!
//! Port of `@datazen/frontend/app` (`packages/frontend/src/app.ts`, T049).
//! That file is a one-line barrel — it only re-exports `startSharedApp` and
//! `StartSharedAppOptions` from `./bootstrap/startSharedApp` — and it is
//! separate from the light `.` entry on purpose: `startSharedApp` transitively
//! owns the whole shared app graph (App, stores, PRO host-module table,
//! global CSS), while the desktop platform adapters consume only the light
//! surface (ports, contracts, capability bits). Keeping the bootstrap out of
//! `.` means a light consumer's test graph never has to know the app graph
//! exists. The same split holds here: the launch surface below is re-exported
//! at the crate root and nothing else in the crate needs it to render.
//!
//! The barrel dissolves into this module (an X-category pure re-export shell
//! — there is no `bootstrap` module to forward to yet):
//!
//! * `startSharedApp` itself has **no** Rune equivalent yet. Its port is
//!   T047 (`bootstrap/startSharedApp.tsx`, segment-4, split): the settings
//!   preload, locale/icon/PRO init, E2E store bridge and React-root mounting
//!   it performs do not exist in Rune. Do not invent a `start_shared_app`
//!   here; when T047 lands, this doc points at it.
//! * `StartSharedAppOptions` likewise arrives with T047. Its host half
//!   already exists in another shape: `configureHost` (backend binding,
//!   platform port injection, chrome registration) is the host building a
//!   [`datazen_ui_api::DesktopAdapter`] and handing it to
//!   [`run_with_adapter`] / [`app_with_adapter`]; `onSettingsPreloaded`
//!   (the settings preload settling before first paint) is T047's bootstrap
//!   step, not a launch-surface option.
//! * The crate-root re-exports in `lib.rs` (`run`, `run_with_adapter`,
//!   `app_with_adapter`) are this barrel's Rune counterpart: the shared-app
//!   launch surface, kept apart from the light port/contract surface.

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) mod native_sync_window;

// Only a composited replay hosts detached windows. Ordinary replay keeps
// the single-window fallbacks used by the main-window journeys.
fn can_open_detached_window() -> bool {
    !rune::is_headless() || rune::tooling::headless_run().is_some_and(|run| run.desktop().is_some())
}

pub(crate) mod dropped_sql;
#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) mod native_backup_window;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod native_onboarding;
pub(crate) mod native_workspace_sql_file;
pub(crate) mod query_favorite;
mod query_shortcuts;
#[cfg(target_arch = "wasm32")]
mod web_backend;

use crate::constants::{APP_FONTS, APP_FONT_FAMILIES};
use crate::sql_editor;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::query_selected;

#[cfg(not(target_arch = "wasm32"))]
use datazen_ui_api::DemoAdapter;
use datazen_ui_api::DesktopAdapter;
use rune::{
    App, AppSpec, Chord, ChordKey, ChordMod, Cx, El, Ime, Key, KeyEvent, KeyPlatform, Titlebar, Tx,
};

/// The app's one view entry is the root router (React `App.tsx`: `App` →
/// `WindowContent` → `MainPage`). The router's reachable arm composes
/// `MainPage`, which mounts the T110 `ConnectionPage` port as its sub-page
/// together with the connection dialog hosts and the running-execution close
/// host. `ConnectionPage` is *not* the app root: React's `MainPage.tsx:137`
/// renders `<ConnectionPage />` beside those hosts, and owns the load-failure
/// branch the router has to be able to show.
pub fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    crate::i18n::with_language(state.builtin_language(), || {
        let base = if state.sql_close_request.is_some()
            || crate::views::navigator_saved_delete::closing_live(state)
        {
            // Unmount input while the close worker owns a pristine workspace.
            // Only a matching terminal reply can retire its catalog/state.
            let notice = if crate::views::navigator_saved_delete::closing_live(state) {
                "Closing connection before deleting the saved profile…"
            } else {
                "Disconnecting…"
            };
            state.system_dark.set(cx.system_dark());
            rune::col()
                .key("sql-disconnect-pending")
                .w_full()
                .h_full()
                .center()
                .child(rune::text(notice))
        } else {
            crate::views::app_root(state, cx)
        };
        crate::app_approvals::overlay(crate::shell_feedback::overlay(base, state), state)
    })
}

/// The app's window chrome (L3): self-drawn 40pt titlebar and a minimum size
/// aligned with the React/Tauri main window.
const TITLEBAR_HEIGHT: f32 = 40.0;
const WINDOW_MIN_SIZE: (f32, f32) = (960.0, 640.0);

/// Launch the same Rune view on native desktop and WebAssembly.
pub fn run() {
    let app = App::new(AppSpec {
        on_key: Some(app_key),
        poll: Some(app_poll),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        min_size: Some(WINDOW_MIN_SIZE),
        ..AppSpec::new("DataZen", (1440.0, 900.0), init_state, view)
    })
    .titlebar(Titlebar::new(TITLEBAR_HEIGHT))
    .on_ime(app_ime)
    .on_focus(crate::shell_feedback::window_focus)
    .on_visibility(crate::shell_feedback::window_visibility);
    #[cfg(target_os = "macos")]
    let app = crate::native_window_close::install(app);
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let app = app.on_close_request(AppState::native_close_request);
    app.run();
}

/// Launch the native process with the host's own adapter (N2): the live
/// host's entry. `run()` stays the demo process — the in-memory world and
/// its seeded connections; here the adapter the host built owns the real
/// use cases, and the first state consults it before the first frame, as
/// `init_state` does for the demo.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_with_adapter(adapter: Box<dyn DesktopAdapter>) {
    app_with_adapter(adapter).run();
}

/// The same app `run_with_adapter` runs, before it runs (T9): the host
/// installs its own process capabilities — a system tray, say — between the
/// construction and `run`, over the handle the app hands out.
pub fn app_with_adapter(adapter: Box<dyn DesktopAdapter>) -> App<AppState> {
    native_app(adapter, None, None, None)
}

/// Compose a native application with its isolated Workspace App surface
/// provider. The provider is optional so adapters without a real sandbox do
/// not advertise contributed pages.
pub fn app_with_adapter_and_wapp_page_host(
    adapter: Box<dyn DesktopAdapter>,
    host: std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>,
) -> App<AppState> {
    native_app(adapter, None, Some(host), None)
}

/// Opt in at the composition root. The ordinary and demo app paths do
/// not register a provider or expose an entry.
pub fn app_with_adapter_and_query_tool(
    adapter: Box<dyn DesktopAdapter>,
    provider: Box<dyn crate::query_tool::NativeQueryTool>,
) -> App<AppState> {
    native_app(adapter, Some(provider), None, None)
}

/// Compose the WebAssembly application at a validated Rune tool deep link.
#[cfg(target_arch = "wasm32")]
pub(crate) fn app_with_web_tool(
    adapter: Box<dyn DesktopAdapter>,
    operation: Option<datazen_ui_api::native_transfer::MigrationOperation>,
) -> App<AppState> {
    native_app(adapter, None, None, operation)
}

fn native_app(
    adapter: Box<dyn DesktopAdapter>,
    provider: Option<Box<dyn crate::query_tool::NativeQueryTool>>,
    wapp_page_host: Option<std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>>,
    initial_tool: Option<datazen_ui_api::native_transfer::MigrationOperation>,
) -> App<AppState> {
    let app = App::new(AppSpec {
        on_key: Some(app_key),
        poll: Some(app_poll),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        min_size: Some(WINDOW_MIN_SIZE),
        ..AppSpec::new("DataZen", (1440.0, 900.0), init_state, view)
    })
    .titlebar(Titlebar::new(TITLEBAR_HEIGHT));
    #[cfg(target_os = "macos")]
    let app = crate::native_window_close::install(crate::views::shell_menu::install_tools(
        app,
        adapter.as_ref(),
    ));
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let app = app.on_close_request(AppState::native_close_request);
    // The spec's `init` is a plain fn pointer; `App::init` takes the closure
    // that captured the host's adapter instead.
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    let opener = app.handle();
    app.init(move || {
        let mut state = crate::bootstrap::start_main_window(Some(adapter));
        state.query_tool.provider = provider;
        state.wapp_page_surface_host = wapp_page_host;
        if let Some(operation) = initial_tool {
            let tool = match operation {
                datazen_ui_api::native_transfer::MigrationOperation::DataSync => {
                    crate::native_transfer_state::NativeTool::SyncPreview
                }
                datazen_ui_api::native_transfer::MigrationOperation::SchemaDiff => {
                    crate::native_transfer_state::NativeTool::SchemaDiff
                }
                datazen_ui_api::native_transfer::MigrationOperation::DataTransfer => {
                    crate::native_transfer_state::NativeTool::Transfer
                }
            };
            state.select(Section::Tools);
            state.set_native_tool(tool);
            state.sync_desktop_connections();
        }
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        let state = {
            let mut state = state;
            state.set_native_app_handle(opener);
            state
        };
        state
    })
    .on_ime(app_ime)
    .on_focus(crate::shell_feedback::window_focus)
    .on_visibility(crate::shell_feedback::window_visibility)
}

/// The native demo starts with its in-memory adapter. The web build uses
/// the shared bootstrap's default adapter until a host injects one.
pub fn init_state() -> AppState {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::bootstrap::start_main_window(Some(Box::new(DemoAdapter::default())))
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::bootstrap::start_main_window(None)
    }
}

// Shared with the status hint; table import still has its own key-specific
// first refusal in app_key, before this state-only modal/overlay fence.
pub(crate) fn workspace_fallback_keys_blocked(state: &AppState) -> bool {
    crate::data_grid::detail::blocks_grid_keys(state)
        || state.table_commit_confirmation_active()
        || state.native_row_deletion_active()
        || crate::data_grid::binary_load::active(state)
        || crate::views::structure::column_review_active(state)
        || state.sql_close_request.is_some()
        || crate::views::navigator_saved_delete::closing_live(state)
        || crate::views::navigator_saved_delete::blocks_keys(state)
        || crate::views::navigator_saved_object_filter::blocks_keys(state)
        || state.global_query_history_active()
        || crate::views::navigator::connection_export_live::active(state)
        || crate::views::navigator::native_monitor::confirmation_active(state)
        || crate::views::navigator::native_objects::privileges::confirmation_active(state)
        || crate::views::navigator::native_objects::privileges::grant_form_active(state)
        || crate::views::navigator::native_objects::document::confirmation_active(state)
        || crate::views::navigator::native_batch_export::active(state)
        || crate::views::navigator::native_batch_export::single::active(state)
        || state.native_query_favorite_active()
        || state.native_query_transactions.blocks_execution(state)
        || state.query_safety_notice_active()
        || crate::views::navigator::folder_live::blocks_keys(state)
        || state.query_editor_tabs.context_point.is_some()
        || state.active_history_menu().is_some()
        || crate::views::workspace::query_favorite_ui::active(state)
        || (state.active == Section::Workspace
            && state.native_kv.is_none()
            && state.query_editor_tabs.tab_close_menu.is_some())
        || state.query_snippet_menu_owner().is_some()
        || crate::data_grid::freeze::blocks_grid_keys(state)
        || crate::data_grid::field_filter::blocks_grid_keys(state)
        || crate::data_grid::filter_sql::blocks_grid_keys(state)
        || crate::views::er::open_table::active(state)
        || crate::views::navigator_object_structure::active(state)
}

pub fn app_key(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if state.app_approval_active() {
        // Rune's paging fallback only considers scroll views inside the active modal.
        return !matches!(ev.key, Key::PageUp | Key::PageDown | Key::Home | Key::End);
    }
    if shell_dialog_blocks_keys(state) {
        // Keep application shortcuts out of the obscured view. Rune's
        // focused modal still handles its own traversal and text selection.
        return scroll_shell_dialog(state, ev, tx) || (!ev.is_command('a') && !ev.is_command('c'));
    }
    if crate::views::native_table_import::active(state) {
        return !matches!(ev.key, Key::PageUp | Key::PageDown | Key::Home | Key::End);
    }
    // The retained History drawer is modal even where the desktop menu and
    // navigation rail remain visible. Its own focused widgets, selection
    // and scrolling keep their regular Rune key handling.
    // The Dashboard editor owns its shortcuts. Never dispatch application
    // accelerators to the obscured shell, while preserving text operations.
    if state.dashboard_widget_editor_active() {
        return ev.mods.cmd
            && !['a', 'c', 'v', 'x', 'z', 'y']
                .into_iter()
                .any(|c| ev.is_command(c));
    }
    if state.retained_dashboard_history_active() {
        return ev.mods.cmd && !ev.is_command('a') && !ev.is_command('c');
    }
    if workspace_fallback_keys_blocked(state) || state.toolbar_history_clear_dialog().is_some() {
        return true;
    }
    if matches!(state.active, Section::Connections | Section::Workspace) {
        if ev.is_command('f') && ev.mods.shift {
            state.navigator_hidden = false;
            state.open_sql_search();
            tx.focus("hub-search", true);
            return true;
        }
    }
    if query_shortcuts::close_window(state, ev, tx)
        || query_shortcuts::new_query(state, ev, tx)
        || crate::views::shell_menu::shortcut(state, ev, tx)
    {
        return true;
    }
    if state.active != Section::Workspace {
        // T145: the workflow page's yaml document takes the keyboard while
        // the edit pane's yaml mode is the active panel (the lite editor's
        // `workflow_editing` gate this replaces).
        return state.active == Section::Workflows
            && state.workflow_yaml_focused()
            && sql_editor::on_key(&mut state.workflow_yaml, ev, tx);
    }
    // The selected query stays owned while the explicit database-row ER
    // view is in front. Only the mounted controls and global shortcuts above
    // get keys; the hidden editor/result/grid must not receive the fallback.
    if state.database_row_er_foreground() {
        return false;
    }
    if matches!(ev.key, Key::Delete | Key::Backspace)
        && ev.mods == rune::Mods::default()
        && tx.focused() == Some("data-grid-scroll")
        && state.grid.has_row_selection()
        && state.request_native_row_deletion("data-grid-scroll", tx)
    {
        return true;
    }
    if query_selected(state) {
        if state.query_tool_mounted() {
            if matches!(ev.key, Key::Escape) {
                if state.hide_query_tool(true) {
                    state.focus_query_tool_editor(tx);
                }
                return true;
            }
            return false;
        }
        if sql_editor::goto_line::holds_focus(state, tx) {
            return true;
        }
        if crate::views::result_workspace::native_result_find::escape_if_focused(state, ev, tx) {
            return true;
        }
        // The mounted Find/Go-to-line controls and Results get their own
        // Escape first. Let the ordinary editor handler dismiss an open
        // completion before reducing the current Query's selection.
        if ev.key == Key::Escape
            && ev.mods == rune::Mods::default()
            && state.owns_query_document_shortcut(tx)
            && !state.sql.has_completion()
        {
            let selection = state.sql.selection();
            let main = selection.main();
            if selection.len() > 1 || main.anchor != main.head {
                let head = main.head;
                // A working explicit Native Format assignment keeps its
                // precedence when no higher-priority Escape owner took it.
                if state.format_query_shortcut(ev, tx) {
                    return true;
                }
                state.sql.set_main_caret(head);
                return true;
            }
        }
        if sql_editor::is_manual_completion_key(ev, tx) {
            // Neither the result grid nor a focused Find/modal field may
            // lend its key to the Query document, even if it was focused
            // earlier. Let unrelated controls/OS keep their own bindings.
            if !state.owns_query_document_shortcut(tx) {
                return false;
            }
            if !tx.key_repeat() {
                state.request_native_query_completion();
            }
            return true;
        }
        if query_shortcuts::execute(state, ev, tx) {
            return true;
        }
        if query_favorite::shortcut(state, ev, tx) {
            return true;
        }
        let comment = Chord::new(ChordKey::Char('/')).with(ChordMod::Primary);
        if comment.matches_tx(ev, tx) && state.owns_query_document_shortcut(tx) {
            if !tx.key_repeat() {
                state.sql.toggle_query_line_comments();
            }
            return true;
        }
        if let Key::Text(text) = &ev.key {
            if !ev.mods.cmd
                && !ev.mods.ctrl
                && !ev.mods.logo
                && matches!(text.as_str(), "(" | ")" | "[" | "]" | "{" | "}")
                && state.owns_query_document_shortcut(tx)
                && state.sql.type_query_bracket(text)
            {
                return true;
            }
        }
        if ev.mods.cmd {
            let old_run = matches!(ev.key, Key::Enter);
            if state.uses_alternate_execute_shortcut() {
                let alternate = Chord::new(ChordKey::Char('r')).with(ChordMod::Primary);
                let matches = alternate.matches_tx(ev, tx);
                if matches || old_run {
                    if matches && !tx.key_repeat() && state.owns_query_execution_shortcut(tx) {
                        state.request_query_run_ask(
                            tx,
                            crate::query_editor_tabs::execution_ask::Opener::Editor,
                        );
                    }
                    // A retired Mod+Enter must not reach the ordinary Enter
                    // handler (newline), and a held Mod+R must not re-run.
                    return true;
                }
            } else if old_run {
                // Like the focused React editor and our custom execute
                // shortcut, the default may not borrow the Query document
                // from Results, another control, or an active composition.
                // Native's explicit legacy Results rerun is a separate
                // Shift+Mod binding, not the default editor command or Run Script.
                let results_rerun = Chord::new(ChordKey::Enter)
                    .with(ChordMod::Primary)
                    .with(ChordMod::Shift)
                    .matches_tx(ev, tx)
                    && state.owns_results_rerun_shortcut(tx);
                if !tx.key_repeat() {
                    if results_rerun {
                        if let Some(id) = state.selected_query_result {
                            state.run_query_from(
                                tx,
                                crate::query_editor_tabs::execution_ask::Opener::Results(id),
                            );
                        }
                    } else if state.owns_query_execution_shortcut(tx) {
                        state.request_query_run_ask(
                            tx,
                            crate::query_editor_tabs::execution_ask::Opener::Editor,
                        );
                    }
                }
                // A reserved modified Enter is never an editor newline.
                return true;
            }
        }
        let select_occurrences = Chord::new(ChordKey::Char('l'))
            .with(ChordMod::Primary)
            .with(ChordMod::Shift);
        let owns_select_occurrences =
            select_occurrences.matches_tx(ev, tx) && state.owns_query_document_shortcut(tx);
        let select_next_occurrence = Chord::new(ChordKey::Char('d')).with(ChordMod::Primary);
        let owns_next_occurrence =
            select_next_occurrence.matches_tx(ev, tx) && state.owns_query_document_shortcut(tx);
        let owns_format_shortcut = state.owns_query_document_shortcut(tx);
        // T1: after a result cell is pressed the result grid holds the
        // keyboard: arrows walk its selection, Command-C copies TSV. Typing
        // or Escape hands the keys back to the editor, and so does any key
        // the grid does not answer.
        if state.result_focused {
            let find = Chord::new(ChordKey::Char('f')).with(ChordMod::Primary);
            if tx.focused() == Some("result-data-grid-scroll") && find.matches_tx(ev, tx) {
                crate::views::result_workspace::native_result_find::open(state, tx);
                return true;
            }
            if tx.focused() == Some("result-data-grid-scroll")
                && ev.mods == rune::Mods::default()
                && ev.key == Key::Enter
            {
                if let Some((row, column)) = state
                    .result_grid
                    .as_ref()
                    .filter(|grid| grid.has_selection())
                    .map(|grid| grid.focus())
                {
                    let edit =
                        crate::views::result_workspace::live_write::editable_column(state, column);
                    if edit {
                        crate::views::result_workspace::live_write::start_edit(
                            state, tx, row, column,
                        );
                        return true;
                    }
                }
            }
            if matches!(ev.key, Key::Escape) {
                if let Some(grid) = state.result_grid.as_mut() {
                    grid.clear_selection();
                }
                state.result_focused = false;
                return true;
            } else if matches!(ev.key, Key::Text(_)) {
                state.result_focused = false;
            } else if state
                .result_grid
                .as_mut()
                .is_some_and(|grid| crate::data_grid::on_key(grid, ev, tx))
            {
                return true;
            } else {
                state.result_focused = false;
            }
        }
        if ev.key == Key::Escape {
            state.cancel_pending_alias_columns();
        }
        if !state.catalog_completion_current() {
            state.sql.clear_catalog_completion();
        }
        // A Tauri user can explicitly assign a printable key. Honor that
        // assignment before its literal insertion, but after the existing
        // shell, modal, editor-special and execution routes above. Stock
        // typing and no-provider hosts keep the same input behavior.
        let format_before_edit = matches!(ev.key, Key::Text(_)) && !ev.mods.cmd && !ev.mods.ctrl;
        let select_line = Chord::new(ChordKey::Char('l')).with(match KeyPlatform::current() {
            KeyPlatform::Mac => ChordMod::Ctrl,
            _ => ChordMod::Alt,
        });
        let owns_select_line = owns_format_shortcut && select_line.matches_tx(ev, tx);
        // Preserve an existing explicit Native Format assignment to this
        // chord. Otherwise the stock select-line key must precede text input.
        if owns_format_shortcut
            && (format_before_edit || owns_select_line)
            && state.format_query_shortcut(ev, tx)
        {
            return true;
        }
        // A user-assigned Close Tab chord can end in a printable key (for
        // example Alt+W). Give it first refusal before the SQL editor turns
        // that key into draft text.
        if query_shortcuts::close_focused_query(state, ev, tx) {
            return true;
        }
        if owns_select_line && state.owns_query_document_shortcut(tx) {
            state.sql.select_query_lines();
            return true;
        }
        let consumed = sql_editor::on_query_key(&mut state.sql, ev, tx);
        if consumed
            && (matches!(ev.key, Key::Backspace)
                || (matches!(ev.key, Key::Text(_)) && !ev.mods.cmd && !ev.mods.ctrl))
        {
            state.refresh_native_from_completion();
        }
        let delete_lines = Chord::new(ChordKey::Char('k'))
            .with(ChordMod::Primary)
            .with(ChordMod::Shift);
        if !consumed
            && owns_format_shortcut
            && delete_lines.matches_tx(ev, tx)
            && state.owns_query_document_shortcut(tx)
        {
            // Keep a working explicit Native Format assignment to this chord.
            if state.format_query_shortcut(ev, tx) {
                return true;
            }
            state.sql.delete_query_lines();
            return true;
        }
        let indent_more = Chord::new(ChordKey::Char(']')).with(ChordMod::Primary);
        if !consumed
            && owns_format_shortcut
            && indent_more.matches_tx(ev, tx)
            && state.owns_query_document_shortcut(tx)
        {
            if state.format_query_shortcut(ev, tx) {
                return true; // keep an existing actionable explicit Format assignment
            }
            state.sql.indent_query_lines_more();
            return true;
        }
        // Lower-priority stock binding: actual shell, Execute/Save and editor
        // commands above keep first refusal, as in the React Query keymap.
        // Use the focus at arrival, not one released by handling Results.
        if !consumed && owns_select_occurrences && state.owns_query_document_shortcut(tx) {
            return state.sql.select_current_occurrences();
        }
        if !consumed && owns_next_occurrence && state.owns_query_document_shortcut(tx) {
            use sql_editor::select_next_occurrence::SelectionAdvance;
            if let Some(SelectionAdvance::Added(byte)) = state.sql.select_next_query_occurrence() {
                sql_editor::reveal_query_byte(state, tx, byte, false);
            }
            // The stock binding prevents its default even if all matches
            // were already picked; only the focused Query owns that policy.
            return true;
        }
        return consumed
            || (owns_format_shortcut
                && !format_before_edit
                && state.format_query_shortcut(ev, tx))
            || (owns_format_shortcut && query_shortcuts::add_vertical_carets(state, ev, tx));
    }
    if query_shortcuts::close_clean_table(state, ev, tx) {
        return true;
    }
    if state.grid.has_page() {
        return crate::data_grid::on_table_key(state, ev, tx);
    }
    false
}

pub fn app_poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    // T144: the home's per-row copy marker carries a real deadline; when the
    // runtime wakes at expiry the label must revert on the next frame.
    let mut dirty = crate::views::home_copy_tick(state, now);
    dirty |= crate::views::workspace::poll_workspace_pages(state, tx);
    dirty |= crate::data_grid::quick_filter::poll_blur(state, tx);
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    {
        dirty |= native_sync_window::poll_open(state, tx);
        dirty |= native_backup_window::poll_backup_window(state, tx);
    }
    dirty |= crate::native_create_table::poll(state, tx);
    dirty |= crate::native_admin_create::poll(state, tx);
    dirty |= crate::native_create_user::poll(state, tx);
    dirty |= crate::native_close_database::poll(state, tx);
    dirty |= crate::native_drop_database::poll(state, tx);
    dirty |= crate::native_drop_relation::poll(state, tx);
    dirty |= crate::native_drop_schema::poll(state, tx);
    dirty |= crate::native_truncate_table::poll(state, tx);
    dirty |= state.tick_global_query_history(now);
    dirty |= state.tick_home_recent_queries(tx);
    dirty |= crate::native_result_message::poll(state, now);
    dirty |= crate::native_app_archive::poll(state, tx);
    dirty |= state.expire_running_close_copy(now);
    let covered = state.app_approval_active() || shell_dialog_blocks_keys(state);
    dirty |= crate::shell_feedback::poll(state, now, tx, covered);
    dirty |= native_workspace_sql_file::poll(state, tx);
    dirty |= dropped_sql::poll(state, tx);
    dirty |= state.poll_native_legacy_snippets();
    dirty |= crate::views::navigator::connection_export_live::poll(state, now, tx);
    dirty |= state.retire_unmounted_workflow_csv();
    dirty |= crate::views::navigator_saved_delete::poll(state, tx);
    dirty |= crate::views::navigator::folder_live::retire_stale(state);
    dirty |= crate::views::navigator_object_structure::retire_stale(state);
    dirty |= state.query_copy_feedback_tick(now);
    dirty |= state.native_transfer.tick_operation_error_copy(now);
    dirty |= state.tick_native_prompts(now);
    dirty |= state.tick_workflow_retention_focus();
    dirty |= state.tick_query_retention_focus();
    dirty |= state.poll_query_retention();
    dirty |= state.tick_combined_retention_focus();
    dirty |= state.poll_combined_retention();
    dirty |= state.restore_combined_retention_focus(tx);
    // N1: the host's finished jobs land first, whatever section is showing;
    // a delivery redraws (it wrote state or cleared its marker), and stale
    // generations were dropped inside `deliver_host_job`.
    let query_canvas_focused = sql_editor::query_canvas_focused(tx);
    if query_canvas_focused && state.sql.composition().is_some() {
        state.cancel_native_query_format();
        state.cancel_query_regex();
    }
    dirty |= state.retire_alias_columns(query_canvas_focused);
    dirty |= state.poll_table_time_display(now, tx);
    dirty |= crate::views::hub::poll(state, tx);
    dirty |= state.tick_toolbar_history_search(now, tx);
    dirty |= crate::views::native_indexes::poll(state);
    dirty |= crate::views::structure::poll_column_submission(state);
    for delivery in state.desktop.poll_jobs() {
        crate::views::workspace::native_query_export::refocus_failed_export(state, &delivery, tx);
        if let datazen_ui_api::AdapterDelivery::QueryTerminal { generation } = delivery {
            state.finish_running_query_in_window(generation, tx);
        } else {
            if let datazen_ui_api::AdapterDelivery::HistorySqlSaved { export_id, result } =
                &delivery
            {
                state.finish_query_file_save(*export_id, result.is_ok(), tx);
            }
            state.deliver_host_job(delivery);
        }
        dirty = true;
    }
    if state.native_mcp_client.pending_epoch.is_some() {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
    dirty |= crate::data_grid::table_toolbar::poll(state, tx);
    dirty |= state.poll_toolbar_history_clear(now, tx);
    state.restore_native_prompt_focus(tx);
    dirty |= crate::views::native_kv::poll_string_search(state, tx);
    dirty |= crate::views::native_kv::poll_pubsub(state, now, tx);
    state.restore_pending_cell_preview_focus(tx);
    state.retire_stale_row_deletion();
    dirty |= state.retire_stale_database_row_er();
    if state.native_transfer.migration_history_pending()
        || state.native_transfer.database_transfer.busy()
        || state.native_transfer.sql_file.busy()
        || state.native_transfer.profiles.busy()
        || state.native_transfer.schema_deployment.busy()
        || state.native_transfer.formal_sync.busy()
    {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
    dirty |= crate::views::native_table_import::poll(state, tx);
    dirty |= state.poll_native_workflow_widget(tx);
    dirty |= state.poll_integer_tile(now, tx);
    if state.dashboard_query_refresh_pending() {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
    dirty |= state.retire_invalid_exact_dashboard_chart(tx);
    dirty |= crate::views::navigator_saved_object_filter::poll(state, tx);
    dirty |= state.poll_navigator_sql_disconnect();
    dirty |= crate::views::er::metadata::poll(state, tx);
    dirty |= crate::views::navigator::native_objects::poll(state);
    crate::views::navigator::native_objects::privileges::restore_focus(state, tx);
    dirty |= crate::views::navigator_object_structure::poll(state, tx);
    dirty |= crate::views::navigator::native_value_search::poll(state, tx);
    if crate::views::navigator::native_objects::has_pending(state) {
        tx.wake_after(std::time::Duration::from_millis(25));
    }
    dirty |= crate::views::navigator::native_monitor::poll(state, now, tx);
    dirty |= crate::views::navigator::native_batch_export::poll(state, tx);
    dirty |= crate::views::navigator::native_batch_export::single::poll(state, tx);
    dirty |= crate::data_grid::native_export::poll(state, tx);
    if let Some(review) = state.desktop.poll_wapp_zip_review() {
        dirty |= state.deliver_wapp_review(review, tx);
    }
    if let Some(delivery) = state.desktop.poll_wapp_list() {
        dirty |= state.deliver_wapp_list(delivery);
    }
    if let Some(delivery) = state.desktop.poll_wapp_action() {
        dirty |= state.deliver_wapp_action(delivery);
    }
    if state.wapp_action_pending.is_some() {
        tx.wake_after(std::time::Duration::from_millis(40));
    }
    // T009-S7: the AI panel's host sync runs on every section — its
    // mount tracking has to see the workspace being left, so the
    // unmount cancel fires on the transition.
    dirty = state.sync_ai_chat_panel(tx) || dirty;
    dirty |= state.sync_query_nl2sql(tx);
    dirty |= state.sync_query_error_diagnosis(tx);
    dirty |= state.sync_query_error_retry();
    dirty |= state.poll_native_skill_inventory(tx);
    dirty |= state.poll_settings_context_open(tx);
    dirty |= state.sync_query_tool_target();
    dirty |= state.poll_query_tool_metadata(tx);
    dirty |= crate::i18n::with_language(state.builtin_language(), || state.poll_app_approvals(tx));
    dirty |= state.retire_invalid_query_snippet_menu();
    dirty |= crate::views::workspace::query_favorite_ui::poll(state, tx);
    dirty |= state.retire_stale_query_ask(tx);
    dirty |= state.retire_stale_query_review(tx);
    dirty |= state.poll_query_database_switch(tx);
    dirty |= state.poll_native_query_transactions(tx);
    dirty |= state.retire_stale_query_favorite();
    #[cfg(all(target_os = "linux", feature = "native-settings-locale-entry-witness"))]
    {
        dirty |= state.poll_general_locale_entry(tx);
    }
    dirty |= crate::views::installed_language_packs_live::poll_removal_hint(state, tx);
    dirty |= crate::data_grid::detail::poll(state, tx);
    dirty |= crate::data_grid::freeze::retire_stale_menu(state);
    dirty |= crate::data_grid::date_picker::retire_stale(state);
    dirty |= crate::data_grid::binary_load::retire_stale(state);
    dirty |= crate::data_grid::native_column_stats::retire_stale(state);
    dirty |= crate::data_grid::native_column_presentation::poll(state, tx);
    dirty |= crate::data_grid::native_column_presentation::reconcile_grid_plans(state);
    dirty |= crate::data_grid::field_filter::retire_stale_popup(state);
    dirty |= crate::data_grid::filter_sql::retire_stale(state, now);
    if state
        .grid
        .view_read_only_tip_until
        .is_some_and(|deadline| now >= deadline)
    {
        state.grid.view_read_only_tip_until = None;
        dirty = true;
    }
    dirty |= state.restore_query_editor_scroll(tx);
    dirty |= state.poll_native_query_format(now, tx);
    dirty |= state.poll_workflow_format(now, tx);
    dirty |= state.poll_query_regex(now, tx);
    dirty |= state.poll_regex_marks(now, tx);
    // A captured cell might not receive Up once its virtual row or table
    // subtree is gone. Cancel the app's gesture before it can affect a newer grid.
    let table_grid_mounted = state.active == Section::Workspace
        && state.native_kv.is_none()
        && state.er_schema.is_none()
        && state.table_read_error.is_none()
        && state.table_loading.is_none()
        && state.table_view == crate::types::TableView::Data
        && state
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == datazen_ui_api::TabKind::Table);
    dirty |= state.grid.cancel_table_drag_if_needed(table_grid_mounted);
    // A completed job can switch the workspace directly, bypassing Settings'
    // normal navigation handlers. Retire its consent action before rendering
    // the new route, even when no Settings dismissal callback ran.
    dirty |= state.poll_table_time_display(now, tx);
    dirty |= crate::views::native_time_display_live::retire_if_stale(state);
    if state.active != Section::Settings || state.settings_section() != "logging" {
        dirty |= state.retire_native_startup_diagnostics();
    }
    dirty |= state.settle_query_read_only_notice(tx);
    if state.active != Section::Workspace {
        return dirty;
    }
    if query_selected(state) {
        return dirty
            || state
                .result_grid
                .as_mut()
                .is_some_and(|grid| grid.sync_scroll());
    }
    dirty |= sql_editor::goto_line::retire_invalid(state);
    dirty || (state.grid.has_page() && state.grid.sync_scroll())
}

fn scroll_shell_dialog(state: &AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != rune::Mods::default() {
        return false;
    }
    let viewport = if let Some(request) = &state.running_close_request {
        if request.sql.is_empty() {
            "running-close-dialog-body"
        } else {
            "running-close-dialog-code-pre"
        }
    } else if crate::native_result_message::active(state)
        || crate::views::navigator::connection_export_live::active(state)
    {
        "result-message-dialog-body"
    } else {
        return false;
    };
    match ev.key {
        Key::PageUp => tx.scroll_page(viewport, -1),
        Key::PageDown => tx.scroll_page(viewport, 1),
        Key::Home => tx.scroll_to_y(viewport, 0.0),
        Key::End => tx.scroll_to_bottom_instant(viewport),
        _ => return false,
    }
    true
}

fn shell_dialog_blocks_keys(state: &AppState) -> bool {
    state.unsaved_close_active()
        || state.hub.rename.is_some()
        || state.workspace_sql_file.is_some()
        || state.dropped_sql_retry_confirm
        || crate::native_app_archive::active(state)
        || crate::native_result_message::active(state)
        || crate::views::navigator::connection_export_live::active(state)
        || state.running_close_request.is_some()
        || state.import_dialog_open
        || state.connection_dialog_open
        || crate::native_admin_create::active(state)
        || crate::native_create_user::active(state)
        || crate::native_drop_database::active(state)
        || crate::native_drop_relation::active(state)
        || crate::native_drop_schema::active(state)
        || crate::native_truncate_table::active(state)
}

pub fn app_ime(state: &mut AppState, ev: &Ime, tx: &mut Tx) -> bool {
    if state.app_approval_active() || shell_dialog_blocks_keys(state) {
        return true;
    }
    if crate::views::native_table_import::active(state) {
        return true;
    }
    if state.sql_close_request.is_some()
        || crate::views::navigator_saved_delete::closing_live(state)
    {
        return true;
    }
    if crate::views::navigator_saved_object_filter::blocks_keys(state) {
        return true;
    }
    if state.active == Section::Workflows && state.workflow_yaml_focused() {
        return crate::sql_editor::on_ime(&mut state.workflow_yaml, ev);
    }
    // Rune delivers preedit, commit and range selection to the bound field.
    // Its app-level callback still owns IME enable/disable notifications.
    if matches!(ev, Ime::Disabled) && sql_editor::query_canvas_focused(tx) {
        state.sql.preedit("");
        return true;
    }
    false
}

/// Explicit entrypoint for the standalone WebAssembly preview.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start() {
    run();
}
