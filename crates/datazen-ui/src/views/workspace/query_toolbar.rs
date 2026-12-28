//! Query editor actions for the connected workspace toolbar.

use crate::components::query::query_execution_status::{
    CancelActionState, CancelCapability, QueryExecutionStatus, QueryExecutionStatusVm, QueryPhase,
};
use crate::i18n::t;
use crate::icons;
use crate::state_def::AppState;
use crate::views::query::toolbar::refresh_completion_button;
use rune::tok::{self, type_};
use rune::{col, row, text, El, Tx};
use std::rc::Rc;

use super::{native_explain, query_library, query_snippets_menu};

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let database_picker = build_query_database_picker(state, theme, dark, layer);
    let toolbar = toolbar(state, theme, dark, database_picker);
    let toolbar = if state.query_editor_matches_connection() {
        toolbar
    } else {
        col().w_full().child(toolbar).child(
            text(t("hub.otherOwner"))
                .key("query-inactive-owner")
                .font(type_::LABEL)
                .color(crate::ui::theme::colors(dark).warning)
                .w_full()
                .px(12.)
                .py(6.)
                .wrap(),
        )
    };
    if state.query_nl2sql.visible {
        col()
            .key("query-toolbar-and-nl2sql")
            .w_full()
            .min_h(0.0)
            .shrink()
            .child(toolbar)
            .child(crate::query_nl2sql::view(state, dark))
    } else {
        toolbar
    }
}

pub(super) fn toolbar_button(key: &'static str, label: &str, theme: tok::Theme) -> El {
    crate::ui::toolbar::compact_action(key, theme)
        .child(text(label.to_owned()).font(type_::LABEL).color(theme.text))
}

/// An icon does not replace the button's accessible name or visible-on-hover help.
fn query_toolbar_icon(
    key: &'static str,
    label: &str,
    glyph: &'static rune::Icon,
    theme: tok::Theme,
    dark: bool,
    primary: bool,
) -> El {
    let colors = crate::ui::theme::colors(dark);
    // The shared green is bright in both themes; white ink is low-contrast
    // against it in Light, so use the existing dark foreground there.
    let ink = if primary {
        if dark {
            colors.on_accent
        } else {
            colors.fg
        }
    } else {
        theme.text
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(28.0, 28.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if primary {
            colors.query_run
        } else {
            theme.control_off
        })
        .hover_fill(if primary {
            colors.query_run.alpha(0.9)
        } else {
            colors.edge_hi
        })
        .child(rune::icon(glyph, 14.0).color(ink))
}

fn build_query_database_picker(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> Option<El> {
    use crate::ui::kit::kit;
    use rune_kit::Select;

    let (tab, context) = state.query_database_selection()?;
    if state.native_query.is_some() || state.query_loading.is_some() {
        // Preserve the current value and toolbar geometry while a query owns the target.
        return Some(toolbar_button(
            "query-context-database-current",
            &context.current.database,
            theme,
        ));
    }
    let select = Select::new("query-context-database", &context.choices)
        .current(Some(context.current.database.as_str()))
        .width(158.0)
        .open(state.query_database_picker_tab == Some(tab))
        .on_toggle(move |state: &mut AppState| {
            state.query_database_picker_tab =
                (state.query_database_picker_tab != Some(tab)).then_some(tab);
        })
        .on_close(|state: &mut AppState| state.query_database_picker_tab = None)
        .on_choose(move |state: &mut AppState, value: &str, _tx: &mut Tx| {
            state.choose_query_database(tab, value, _tx);
        });
    Some(select.build(kit(dark), layer))
}

/// The toolbar owns a command press, not the format operation. Keep the
/// same editor owner and dispatch path as a pointer/context Format action.
fn query_format_toolbar_button(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    const KEY: &str = "sql-format";

    fn ready(state: &AppState) -> bool {
        state.query_loading.is_none()
            && !state.native_query_selected()
            && state.sql.composition().is_none()
            && !state.sql.doc().trim().is_empty()
    }

    let label = t("query.format");
    let owner = state
        .query_editor_viewport()
        .filter(|owner| owner.owns_current_query(state) && ready(state));
    // Only show a valid current native binding. The existing collision policy
    // already excludes keys owned by New Query / Save Query.
    let hint = owner.as_ref().and_then(|_| {
        let live = state.desktop.native_sql_format_context()?.shortcut?;
        let binding = state.native_home_query_binding(datazen_ui_api::KeymapAction::FormatSql)?;
        if live != binding {
            return None;
        }
        let chord = crate::native_query_format::parse_format_chord(&live)?;
        // The focused editor takes Enter for editing or execution before
        // Format dispatch. When active, the alternate Execute chord takes
        // priority as well; do not advertise either as a Format binding.
        let alternate_execute =
            rune::Chord::new(rune::ChordKey::Char('r')).with(rune::ChordMod::Primary);
        if chord.key() == rune::ChordKey::Enter
            || (state.uses_alternate_execute_shortcut()
                && chord.same_keys(&alternate_execute, rune::KeyPlatform::current()))
        {
            return None;
        }
        Some(format!("{label} ({})", chord.label()))
    });

    let button = query_toolbar_icon(KEY, label, &icons::ICON_WAND_SPARKLES, theme, dark, false)
        .help(hint.as_deref().unwrap_or(label));
    let Some(owner) = owner else {
        return button.disabled(true).layer_opacity(0.5);
    };
    let pointer_owner = owner.clone();
    button
        .focusable(true)
        .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
        .on_press_tx(move |s: &mut AppState, tx| {
            if pointer_owner.owns_current_query(s) && ready(s) {
                s.format_query(tx);
            }
        })
        .on_key(move |s: &mut AppState, event, tx| {
            // Rune already routes Space to the focused button's press. Only
            // add Enter here; returning true also stops the editor's newline.
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || tx.focused() != Some(KEY)
            {
                return false;
            }
            if !tx.key_repeat() && owner.owns_current_query(s) && ready(s) {
                s.format_query(tx);
            }
            true
        })
}

fn toolbar(state: &AppState, theme: tok::Theme, dark: bool, database_picker: Option<El>) -> El {
    use crate::query_editor_tabs::execution_ask::{Opener, RUN_KEY, STRATEGY_KEY};
    let ordinary_run =
        |s: &mut AppState, tx: &mut rune::Tx| s.request_query_run_ask(tx, Opener::Toolbar);
    let run_disabled = state.native_query.is_some()
        || state.connect_loading.is_some()
        || !state.query_editor_matches_connection();
    let running = state.query_loading_for_editor() || state.native_query_selected();
    let icon = query_toolbar_icon(
        RUN_KEY,
        t("query.run"),
        &icons::ICON_PLAY,
        theme,
        dark,
        true,
    );
    let run = if running {
        let vm = QueryExecutionStatusVm {
            phase: QueryPhase::Running,
            cancel_capability: if state.desktop.supports_native_query_stop() {
                CancelCapability::Supported
            } else {
                CancelCapability::Unsupported
            },
            cancel_state: CancelActionState::Available,
            ..Default::default()
        };
        match QueryExecutionStatus::new()
            .vm(vm)
            .stop_key("sql-cancel")
            .on_cancel(|state: &mut AppState| state.cancel_query())
            .build(dark)
        {
            Some(status) => status,
            None => query_toolbar_icon(
                RUN_KEY,
                t("query.run"),
                &icons::ICON_PLAY,
                theme,
                dark,
                true,
            ),
        }
    } else if run_disabled {
        icon.disabled(true).layer_opacity(0.5)
    } else {
        crate::ui::dialog::focused_enter(
            icon.focusable(true)
                .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
                .on_press_tx(ordinary_run),
            RUN_KEY.to_owned(),
            ordinary_run,
        )
    };
    let run_button = |key, label, glyph, disabled, run: fn(&mut AppState)| {
        crate::ui::toolbar::ToolbarButton::<AppState>::new(key, label)
            .icon(glyph)
            .icon_only(true)
            .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
            .disabled(disabled)
            .on_press(run)
            .build(dark)
            .size(28.0, 28.0)
    };
    let mut bar = row()
        .key("query-toolbar-content")
        .h_full()
        .gap(8.0)
        .px(12.0)
        .center_y()
        .children(database_picker)
        .child(run);
    if !running && (!state.desktop.supports_native_query_stop() || state.native_query_selected()) {
        bar = bar.child(
            crate::ui::toolbar::ToolbarButton::<AppState>::new("sql-cancel", t("common.cancel"))
                .icon(&icons::ICON_X)
                .icon_only(true)
                .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
                .on_press(|s| s.cancel_query())
                .build(dark)
                .size(28.0, 28.0),
        );
    }
    if state.query_ask_enabled() || state.query_ask_available() {
        let label = if state.query_ask_enabled() {
            t("query.executionStrategy.ask")
        } else {
            t("query.executionStrategy.currentStatement")
        };
        let button = crate::ui::toolbar::ToolbarButton::<AppState>::new(STRATEGY_KEY, label)
            .icon(&icons::ICON_FILTER)
            .icon_only(true)
            .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
            .build(dark)
            .size(28.0, 28.0)
            .help(format!("{}: {label}", t("query.executionStrategy.title")));
        if state.query_loading.is_none() && state.native_query.is_none() {
            let toggle = |s: &mut AppState, _: &mut rune::Tx| s.toggle_query_ask();
            bar = bar.child(crate::ui::dialog::focused_enter(
                button
                    .focusable(true)
                    .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
                    .on_press_tx(toggle),
                STRATEGY_KEY.to_owned(),
                toggle,
            ));
        } else {
            bar = bar.child(button);
        }
    }
    let save_disabled = state.native_query.is_some()
        || state.query_loading.is_some()
        || !state.has_query_shortcut_context()
        || state.sql.doc().trim().is_empty()
        || state.sql.composition().is_some();
    let save = crate::ui::toolbar::ToolbarButton::<AppState>::new(
        "editor-save-button",
        t("query.close.saveFile"),
    )
    .icon(&icons::ICON_SAVE)
    .icon_only(true)
    .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
    .disabled(save_disabled)
    .build(dark)
    .size(28.0, 28.0);
    bar = bar.child(if save_disabled {
        save
    } else {
        let action = |state: &mut AppState, tx: &mut Tx| state.save_query_file(tx);
        crate::ui::dialog::focused_enter(
            save.focusable(true).on_press_tx(action),
            "editor-save-button".into(),
            action,
        )
    });
    if state.has_query_favorite_shortcut_context() {
        bar = bar.child(
            crate::ui::toolbar::ToolbarButton::<AppState>::new(
                "editor-favorite-button",
                t("hub.addFavorite"),
            )
            .icon(&icons::ICON_STAR)
            .icon_only(true)
            .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
            .disabled(save_disabled)
            .on_press(|s| s.open_query_favorite())
            .build(dark)
            .size(28.0, 28.0),
        );
    }
    bar = bar
        .child(
            crate::ui::toolbar::ToolbarButton::<AppState>::new(
                "query-nl2sql-toggle",
                t("nl2sql.title"),
            )
            .icon(&icons::ICON_SPARKLES)
            .icon_only(true)
            .variant(if state.query_nl2sql.visible {
                crate::ui::toolbar::ToolbarButtonVariant::Secondary
            } else {
                crate::ui::toolbar::ToolbarButtonVariant::Ghost
            })
            .on_press(|state| state.toggle_query_nl2sql())
            .build(dark)
            .size(28.0, 28.0),
        )
        .child(
            row()
                .key("query-toolbar-format-divider")
                .size(1.0, 16.0)
                .mx(2.0)
                .fill(theme.separator)
                .a11y_hidden(),
        )
        .child(query_format_toolbar_button(state, theme, dark))
        // React's query error panel has a separate AI action,
        // t("query.explainError"); the toolbar's Explain is explain.title.
        .child(
            query_toolbar_icon(
                "sql-explain",
                t("explain.title"),
                &icons::ICON_TEXT_SEARCH,
                theme,
                dark,
                false,
            )
            .focusable(true)
            .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
            .on_press(|s: &mut AppState| {
                s.explain_query();
                if native_explain::selected_owner(s).is_some() {
                    // The retained grid is not the visible output while Explain is active.
                    s.result_focused = false;
                }
            }),
        )
        .child(query_snippets_menu::trigger(state, dark))
        .child({
            let mut vm = state.query_completion_refresh.clone();
            vm.db_session_id = state.desktop_connection.clone().unwrap_or_default();
            vm.database = state
                .query_database_selection()
                .map(|(_, context)| context.current.database);
            vm.icon_only = true;
            vm.disabled = state.active != crate::types::Section::Workspace
                || !state.query_editor_matches_connection()
                || state.connect_loading.is_some()
                || state.query_loading.is_some()
                || state.native_query.is_some()
                || state
                    .desktop_catalog
                    .as_ref()
                    .is_none_or(|catalog| catalog.databases.is_empty());
            refresh_completion_button::build(
                &vm,
                Some(Rc::new(|state: &mut AppState, _| {
                    state.request_query_completion_refresh();
                })),
                dark,
            )
            .size(28.0, 28.0)
        });
    if state.desktop.supports_native_query_script() {
        let script_disabled = run_disabled || state.query_loading.is_some();
        bar = bar.child(run_button(
            "sql-run-script",
            t("query.runSelectScript"),
            &icons::ICON_CODE,
            script_disabled,
            AppState::run_query_script,
        ));
    }
    if let Some((scope, label)) = state.query_tool_entry() {
        const KEY: &str = "query-tool-toggle";
        let toggle = move |state: &mut AppState, tx: &mut rune::Tx| {
            if state.toggle_query_tool(&scope) {
                state.focus_query_tool_editor(tx);
            }
        };
        bar = bar.child(crate::ui::dialog::focused_enter(
            crate::ui::toolbar::ToolbarButton::<AppState>::new(KEY, &label)
                .icon(&icons::ICON_TERMINAL)
                .icon_only(true)
                .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
                .build(dark)
                .size(28.0, 28.0)
                .focusable(true)
                .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
                .on_press_tx(toggle.clone()),
            KEY.to_owned(),
            toggle,
        ));
    }
    if state.desktop.supports_native_query_transactions() {
        if state.selected_query_transaction_open() {
            bar = bar
                .child(
                    row()
                        .key("query-toolbar-transaction-divider")
                        .size(1.0, 16.0)
                        .fill(theme.separator)
                        .a11y_hidden(),
                )
                .child(
                    crate::ui::toolbar::ToolbarButton::<AppState>::new(
                        "sql-tx-commit",
                        t("query.commitTx"),
                    )
                    .icon(&icons::ICON_CHECK)
                    .icon_only(true)
                    .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
                    .disabled(running)
                    .on_press(|s| s.query_transaction("Commit"))
                    .build(dark)
                    .size(28.0, 28.0),
                )
                .child(
                    crate::ui::toolbar::ToolbarButton::<AppState>::new(
                        "sql-tx-rollback",
                        t("query.rollbackTx"),
                    )
                    .icon(&icons::ICON_X)
                    .icon_only(true)
                    .variant(crate::ui::toolbar::ToolbarButtonVariant::Danger)
                    .disabled(running)
                    .on_press(|s| s.query_transaction("Rollback"))
                    .build(dark)
                    .size(28.0, 28.0),
                )
                .child(
                    row()
                        .key("query-in-transaction")
                        .role("status")
                        .label(t("query.inTransaction"))
                        .h(24.0)
                        .px(6.0)
                        .center_y()
                        .radius(4.0)
                        .fill(crate::ui::theme::colors(dark).accent.alpha(0.15))
                        .child(text("TX".to_owned()).font(type_::LABEL).color(theme.text)),
                );
        } else {
            bar = bar.child(
                crate::ui::toolbar::ToolbarButton::<AppState>::new(
                    "sql-tx-begin",
                    t("query.beginTx"),
                )
                .icon(&icons::ICON_PLAY)
                .icon_only(true)
                .variant(crate::ui::toolbar::ToolbarButtonVariant::Ghost)
                .disabled(running)
                .on_press(|s| s.query_transaction("Begin transaction"))
                .build(dark)
                .size(28.0, 28.0),
            );
        }
    }
    // CodeMirror finds from its editor shortcut. Keep the same shortcut
    // reachable from the Native toolbar for users who discover actions by eye.
    let find_label = t("query.nativeFind.open");
    let chord = if cfg!(target_os = "macos") {
        "⌘F"
    } else {
        "Ctrl+F"
    };
    bar = bar.child(
        row()
            .key("sql-find-open")
            .role("button")
            .focusable(true)
            .label(find_label)
            .help(format!("{find_label} ({chord})"))
            .w(28.0)
            .h(28.0)
            .center()
            .radius(crate::ui::BUTTON_RADIUS)
            .child(rune::icon(&icons::ICON_SEARCH, 14.0).color(theme.text_secondary))
            .on_press_tx(crate::sql_editor::find_dock::open),
    );
    let safe_mode_label = t("settings.safeMode");
    let safe_mode = (state.desktop.read_native_safe_mode().ok() == Some(true)).then(|| {
        row()
            .key("query-safe-mode")
            .role("status")
            .label(safe_mode_label)
            .help(safe_mode_label)
            .h(20.0)
            .px(6.0)
            .center_y()
            .radius(4.0)
            .fill(crate::ui::theme::colors(dark).warning.alpha(0.15))
            .child(
                text("Safe".to_owned())
                    .font(type_::LABEL)
                    .color(crate::ui::theme::colors(dark).warning),
            )
    });
    // Keep the library toggles in the same horizontally scrollable toolbar as
    // React's History and Favorites actions. Its flexible status section keeps
    // those controls at the trailing edge on wide windows and scrollable on narrow ones.
    bar = bar
        .children(safe_mode)
        .child(
            row()
                .key("query-toolbar-spacer")
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(query_library::controls(state, theme, dark));
    if state.native_query_selected() || state.query_loading_for_editor() {
        bar = bar.child(
            text(if state.uses_alternate_execute_shortcut() {
                t("query.nativeExecuteShortcut.runningModR")
            } else {
                "Command+Enter runs the statement at the cursor"
            })
            .key("query-running-shortcut-hint")
            .font(type_::LABEL)
            .color(theme.text_secondary),
        );
    }
    // Keep every existing action reachable on narrow panes instead of
    // clipping trailing controls (same geometry/overflow rule as React).
    row()
        .key("query-toolbar")
        .role("toolbar")
        .w_full()
        .min_w(0.0)
        .h(36.0)
        .fill(theme.control_track)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.separator)
        .child(
            row()
                .key("query-toolbar-scroll")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .scroll_x()
                .child(bar),
        )
}
