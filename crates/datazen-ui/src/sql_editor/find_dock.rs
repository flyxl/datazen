
use crate::ui::prelude::*;
use datazen_ui_api::native_query_regex::Operation;
use rune::{Key, KeyEvent, Mods};

use crate::{
    i18n::t,
    ui::{field::TextField, toggle::Checkbox},
    AppState,
};

use super::{model::SqlEditor, view::editor_font};

const FIND_INPUT: &str = "sql-find-input";

fn command(event: &KeyEvent, ch: char) -> bool {
    event.is_command(ch) && !event.mods.alt && (!event.mods.logo || event.mods.cmd)
}

fn direction(event: &KeyEvent) -> Option<bool> {
    let Mods {
        shift,
        alt,
        ctrl,
        cmd,
        logo,
        ..
    } = event.mods;
    if command(event, 'g') || (event.key == Key::Function(3) && !alt && !ctrl && !cmd && !logo) {
        Some(!shift)
    } else {
        None
    }
}

pub(crate) fn open(state: &mut AppState, tx: &mut Tx) {
    if state.query.active_editor.sql.composition().is_some() {
        return;
    }
    tx.instant();
    state.query.active_editor.results.focused = false;
    state.query.active_editor.sql.completion_close();
    if !state.query.active_editor.sql.find_input.focused {
        let main = state.query.active_editor.sql.selection().main();
        let selected = &state.query.active_editor.sql.doc()[main.from()..main.to()];
        if !selected.is_empty() && selected.encode_utf16().count() <= 100 {
            let query = selected.replace('\n', "\\n");
            if state.query.active_editor.sql.find_input.text != query {
                state.query.active_editor.sql.find_input = rune::TextEdit::new(query);
                state.query.active_editor.sql.find_unsafe_range = false;
            }
        }
    }
    state.query.active_editor.sql.find_open = true;
    state.query.active_editor.sql.focused = false;
    state.query.active_editor.sql.find_input.anchor = 0;
    state.query.active_editor.sql.find_input.focus = state.query.active_editor.sql.find_input.text.len();
    tx.focus(FIND_INPUT, tx.by_keys());
}

fn close(state: &mut AppState, tx: &mut Tx) {
    tx.instant();
    state.cancel_query_regex();
    state.query.active_editor.sql.dismiss_find();
    state.query.active_editor.results.focused = false;
    state.query.active_editor.sql.focus();
    tx.focus(super::QUERY_EDITOR, false);
}

pub(super) fn reveal_selection(state: &AppState, tx: &mut Tx) {
    let main = state.query.active_editor.sql.selection().main();
    super::reveal_query_byte(state, tx, main.from(), false);
}

fn navigate(state: &mut AppState, tx: &mut Tx, next: bool) {
    if state.query.active_editor.sql.find_regex {
        if !state.query.active_editor.sql.find_open {
            open(state, tx);
            return;
        }
        state.begin_query_regex(
            if next {
                Operation::Next
            } else {
                Operation::Previous
            },
            tx,
        );
        return;
    }
    let found = if next {
        state.query.active_editor.sql.find_from_bar()
    } else {
        state.query.active_editor.sql.find_previous_from_bar()
    };
    if found {
        reveal_selection(state, tx);
    }
}

pub(crate) fn canvas_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.query.active_editor.sql.composition().is_some() {
        return false;
    }
    if command(event, 'f') && !event.mods.shift {
        open(state, tx);
    } else if let Some(next) = direction(event) {
        if state.query.active_editor.sql.find_input.text.is_empty() {
            open(state, tx);
        } else {
            navigate(state, tx, next);
        }
    } else if state.query.active_editor.sql.find_open && event.key == Key::Escape && event.mods == Mods::default() {
        close(state, tx);
    } else {
        return false;
    }
    true
}

fn panel_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.query.active_editor.sql.find_open {
        (event.key == Key::Enter && event.mods.cmd) || canvas_key(state, event, tx)
    } else {
        false
    }
}

fn find_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Enter {
        if !event.mods.cmd && !event.mods.ctrl && !event.mods.alt && !event.mods.logo {
            navigate(state, tx, !event.mods.shift);
        }
        true
    } else {
        panel_key(state, event, tx)
    }
}

fn replace_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Enter {
        if event.mods == Mods::default() {
            replace_next(state, tx);
        }
        true
    } else {
        panel_key(state, event, tx)
    }
}

fn replace_next(state: &mut AppState, tx: &mut Tx) {
    if state.query.active_editor.sql.find_regex {
        state.begin_query_regex(Operation::ReplaceNext, tx);
    } else if state.query.active_editor.sql.replace_current_from_bar() {
        reveal_selection(state, tx);
    }
}

fn button(key: &str, label: &str, ink: rune::Color, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    crate::ui::button::action(key, label)
        .h(22.0)
        .px(6.0)
        .center_y()
        .framed(k, crate::ui::BUTTON_RADIUS, k.c.bg_base)
        .child(styled_text(label.to_owned(), rune::tok::type_::LABEL, ink))
}

fn field<'a>(key: &'static str, edit: &'a rune::TextEdit, label: &str) -> TextField<'a> {
    TextField::standard(key, edit)
        .height(22.0)
        .width(148.0)
        .text_style(editor_font())
        .label(label)
        .placeholder(label)
}

pub(super) fn panel(
    editor: &SqlEditor,
    ink: rune::Color,
    dark: bool,
    owner: Option<crate::query_editor_tabs::QueryEditorViewport>,
    supports_regex: bool,
) -> El {
    const INSET_X: f32 = 6.0;
    const INSET_Y: f32 = 3.0;
    const ROW_H: f32 = 22.0;
    const CLOSE_SIZE: f32 = 20.0;
    let all = owner.clone().map(|owner| {
        let label = t("query.nativeFind.selectAllMatches");
        button(
            "sql-find-select-all-matches",
            t("query.nativeFind.all"),
            ink,
            dark,
        )
        .label(label)
        .help(label)
        .on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
            if state.query.active_editor.sql.find_open && owner.owns_current_query(state) {
                if state.query.active_editor.sql.find_regex {
                    state.begin_query_regex(Operation::SelectAll, tx);
                } else {
                    state.query.active_editor.sql.select_all_literal_matches_from_bar();
                }
            }
        })
    });
    let k = crate::ui::kit::kit(dark);
    let regex = owner.clone().filter(|_| supports_regex).map(|owner| {
        Checkbox::new("sql-find-regex", editor.find_regex)
            .label(t("query.nativeFind.regex"))
            .on_toggle(move |state: &mut AppState| {
                if owner.owns_current_query(state) && state.query.active_editor.sql.find_open {
                    state.cancel_query_regex();
                    state.cancel_regex_marks();
                    state.query.active_editor.sql.find_regex = !state.query.active_editor.sql.find_regex;
                    state.query.active_editor.sql.find_unsafe_range = false;
                }
            })
            .build(k)
            .h(22.0)
    });
    let regex_status = editor
        .regex_error
        .and_then(super::regex_find::status)
        .map(|message| {
            k.error_text(t(message), rune::tok::type_::LABEL)
                .key("sql-find-regex-status")
                .role("status")
        });
    let owns = |owner: Option<crate::query_editor_tabs::QueryEditorViewport>| {
        move |s: &AppState| {
            s.query.active_editor.sql.find_open && owner.as_ref().is_none_or(|o| o.owns_current_query(s))
        }
    };
    let next = owns(owner.clone());
    let prev = owns(owner.clone());
    let current = owns(owner.clone());
    let replace_all = owns(owner.clone());
    let warning = editor.find_unsafe_range.then(|| {
        k.error_text(t("query.nativeFind.unsafeUnicode"), rune::tok::type_::LABEL)
            .key("sql-find-unsafe-unicode")
            .role("status")
    });
    let close_label = t("resultFind.close");
    let close_button = crate::ui::button::hinted_action("sql-find-close", close_label)
        .pin(
            None,
            Some(INSET_Y + (ROW_H - CLOSE_SIZE) / 2.0),
            Some(INSET_X),
            None,
        )
        .size(CLOSE_SIZE, CLOSE_SIZE)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.surface_raised)
        .child(styled_text("×", rune::tok::type_::LABEL, ink).a11y_hidden())
        .on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
            if state.query.active_editor.sql.find_open
                && owner
                    .as_ref()
                    .is_none_or(|owner| owner.owns_current_query(state))
            {
                close(state, tx);
            }
        });
    crate::ui::layout::full_column("sql-find-bar")
        .h(52.0)
        .min_w(0.0)
        .gap(2.0)
        .px(INSET_X)
        .py(INSET_Y)
        .role("group")
        .label(t("query.nativeFind.open"))
        .fill(k.c.bg_deep)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .on_key(panel_key)
        .child(
            row().fit_width().h(ROW_H).pr(CLOSE_SIZE + INSET_X).child(
                row()
                    .key("sql-find-conditions-scroll")
                    .flex_width()
                    .h(ROW_H)
                    .gap(INSET_X)
                    .center_y()
                    .scroll_x()
                    .child(
                        field(FIND_INPUT, &editor.find_input, t("query.nativeFind.find"))
                            .on_edit(|state: &mut AppState| &mut state.query.active_editor.sql.find_input)
                            .on_change(|state: &mut AppState, _| {
                                state.cancel_query_regex();
                                state.query.active_editor.sql.find_unsafe_range = false;
                            })
                            .on_key(find_key)
                            .build(dark),
                    )
                    .child(
                        button("sql-find-next", t("query.nativeFind.next"), ink, dark).on_press(
                            move |state: &mut AppState, tx: &mut rune::Tx| {
                                if next(state) {
                                    navigate(state, tx, true);
                                }
                            },
                        ),
                    )
                    .child(
                        button("sql-find-prev", t("query.nativeFind.previous"), ink, dark)
                            .on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
                                if prev(state) {
                                    navigate(state, tx, false);
                                }
                            }),
                    )
                    .children(all)
                    .child(
                        Checkbox::new("sql-find-match-case", editor.find_match_case)
                            .label(t("query.nativeFind.matchCase"))
                            .on_toggle(|state: &mut AppState| {
                                state.cancel_query_regex();
                                state.query.active_editor.sql.find_match_case = !state.query.active_editor.sql.find_match_case;
                                state.query.active_editor.sql.find_unsafe_range = false;
                            })
                            .build(k)
                            .h(22.0),
                    )
                    .children(regex)
                    .child(
                        Checkbox::new("sql-find-whole-word", editor.find_whole_word)
                            .label(t("query.nativeFind.wholeWord"))
                            .on_toggle(|state: &mut AppState| {
                                state.cancel_query_regex();
                                state.query.active_editor.sql.find_whole_word = !state.query.active_editor.sql.find_whole_word;
                                state.query.active_editor.sql.find_unsafe_range = false;
                            })
                            .build(k)
                            .h(22.0),
                    )
                    .children(warning)
                    .children(regex_status),
            ),
        )
        .child(
            row()
                .fit_width()
                .h(22.0)
                .gap(6.0)
                .center_y()
                .scroll_x()
                .child(
                    field(
                        "sql-replace-input",
                        &editor.replace_input,
                        t("resultFind.replacementPlaceholder"),
                    )
                    .on_edit(|state: &mut AppState| &mut state.query.active_editor.sql.replace_input)
                    .on_change(|state: &mut AppState, _| state.cancel_query_regex())
                    .on_key(replace_key)
                    .build(dark),
                )
                .child(
                    button(
                        "sql-replace-current",
                        t("resultFind.replaceNext"),
                        ink,
                        dark,
                    )
                    .on_press(
                        move |state: &mut AppState, tx: &mut rune::Tx| {
                            if current(state) {
                                replace_next(state, tx);
                            }
                        },
                    ),
                )
                .child(
                    button(
                        "sql-replace-all",
                        t("query.nativeFind.replaceAll"),
                        ink,
                        dark,
                    )
                    .on_press(
                        move |state: &mut AppState, tx: &mut rune::Tx| {
                            if !replace_all(state) {
                                return;
                            }
                            if state.query.active_editor.sql.find_regex {
                                state.begin_query_regex(Operation::ReplaceAll, tx);
                            } else {
                                state.query.active_editor.sql.replace_all_from_bar();
                            }
                        },
                    ),
                )
                .child(
                    button("sql-add-cursor", t("query.nativeFind.addCursor"), ink, dark)
                        .on_press(|state: &mut AppState| state.query.active_editor.sql.add_cursor_at_end()),
                ),
        )
        .child(close_button)
}
