use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use rune::{col, row, text, El, Key, KeyEvent, Span, TextStyle, Tx};

use crate::ui::palette;

use super::model::SqlEditor;
pub fn editor_font() -> TextStyle {
    TextStyle::new(13.0, 400.0)
}

pub(crate) fn query_font_family(family: datazen_ui_api::EditorFontFamily) -> rune::tok::Family {
    use datazen_ui_api::EditorFontFamily::*;
    match family {
        Bundled => rune::tok::Family::Mono,
        System => rune::tok::Family::SystemMono,
    }
}

// Expand an unambiguous saved name only in an otherwise empty document.
// Store values are literal SQL, including dollar signs and braces.
fn expand_saved_snippet(state: &mut crate::AppState) -> bool {
    let draft = &state.sql;
    let range = draft.selection().main();
    if draft.selection().len() != 1 || range.anchor != range.head || draft.composition().is_some() {
        return false;
    }
    let name = draft.doc().trim_start_matches([' ', '\t']);
    if name.is_empty()
        || range.head != draft.doc().len()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        return false;
    }
    let snippets = state.native_editor_snippets();
    let mut entries = snippets.iter().filter(|s| s.name == name);
    let Some(entry) = entries.next() else {
        return false;
    };
    if entry.sql.is_empty() || entries.next().is_some() {
        return false;
    }
    state
        .sql
        .set_main_selection(range.head - name.len(), range.head);
    state.insert_snippet_sql(&entry.sql);
    true
}

pub(super) fn focused_query_canvas_key(
    state: &mut crate::AppState,
    ev: &KeyEvent,
    tx: &mut Tx,
) -> bool {
    // The active snippet owns Tab before ordinary completion. Preserve Rune
    // focus traversal when no snippet stop, prefix or completion applies.
    // This focused callback runs before Rune traverses, unlike the app fallback.
    if ev.key == Key::Tab
        && (ev.mods == rune::Mods::default()
            || ev.mods
                == (rune::Mods {
                    shift: true,
                    ..rune::Mods::default()
                }))
        && super::query_canvas_focused(tx)
        && state.sql.focused()
        && !state.results.focused
        && state.connect_loading.is_none()
        && state.query_snippet_menu_owner().is_none()
        && state.snippet_edit_owner().is_some()
        && state.query_editor_matches_connection()
        && state.catalog_completion_current()
        && (super::builtin_snippets::step(&mut state.sql, ev.mods.shift)
            || (!ev.mods.shift
                && (super::builtin_snippets::expand_select_all(&mut state.sql)
                    || expand_saved_snippet(state)
                    || state.sql.try_accept_completion())))
    {
        tx.scroll_into_view_in("sql-editor-scroll", "sql-caret");
        return true;
    }

    // Rune would otherwise turn ordinary Space on this focusable non-TextEdit
    // into a button press before the usual application input path sees it.
    if super::query_canvas_focused(tx)
        && state.active == crate::types::Section::Workspace
        && crate::views::query_selected(state)
        && matches!(&ev.key, Key::Text(space) if space == " ")
        && !ev.mods.cmd
        && !ev.mods.ctrl
        && !ev.mods.alt
        && !ev.mods.logo
    {
        // Don't turn an IME's composition-space into a document edit or a
        // generic press; Commit still reaches the existing IME handler.
        if state.sql.composition().is_some() {
            return true;
        }
        state.results.focused = false;
        state.sql.focus();
        return crate::app_key(state, ev, tx);
    }
    super::goto_line::open_key(state, ev, tx) || super::find_dock::canvas_key(state, ev, tx)
}

/// The completion list, drawn in the canvas below the caret line.
pub(super) fn completion_list(
    editor: &SqlEditor,
    ink: rune::Color,
    dark: bool,
    size: f32,
    row_height: f32,
) -> El {
    let bg = palette::editor_bg(dark);
    let sel_bg = palette::editor_selection_bg(dark);
    let detailed =
        (0..editor.completion_items().len()).any(|index| editor.completion_detail(index).is_some());
    let mut list = col()
        .key("sql-completion")
        .w(if editor.completion_scope().is_some() || detailed {
            360.0
        } else {
            170.0
        })
        .radius(6.0)
        .fill(bg);
    for (index, item) in editor.completion_items().iter().enumerate() {
        let selected = index == editor.completion_selected();
        let scope = editor.completion_scope().cloned();
        let alias_serial = editor.alias_completion_serial();
        let label = item.clone();
        let identity = editor.identity.clone();
        let mut option = crate::ui::layout::full_row(format!("sql-completion-item-{index}"))
            .h(row_height)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .fill(if selected { sel_bg } else { bg })
            .child(styled_text(item.clone(), TextStyle::new(size, 400.0), ink));
        if let Some(detail) = editor.completion_detail(index) {
            option = option.help(detail.to_owned()).child(
                styled_text(
                    detail.to_owned(),
                    TextStyle::new((size - 1.0).max(10.0), 400.0),
                    ink.alpha(0.75),
                )
                .key(format!("sql-completion-detail-{index}"))
                .flex_width()
                .truncate(),
            );
        }
        list = list.child(option.on_press(
            move |state: &mut crate::AppState, tx: &mut rune::Tx| {
                if std::rc::Rc::ptr_eq(&identity, &state.sql.identity)
                    && state.catalog_completion_current()
                    && state.sql.completion_scope() == scope.as_ref()
                    && state.sql.alias_completion_serial() == alias_serial
                    && state.sql.completion_items().get(index) == Some(&label)
                    && state.sql.composition().is_none()
                {
                    state.sql.completion_accept_index(index);
                    state.sql.focus();
                    tx.focus(super::QUERY_EDITOR, false);
                    super::reveal_query_byte(state, tx, state.sql.main_head(), false);
                }
            },
        ));
    }
    list
}

pub fn line_row(
    index: usize,
    start: usize,
    line: &str,
    spans: &[Span],
    carets: &[(usize, bool)],
    editor: &SqlEditor,
    dark: bool,
) -> El {
    line_row_with_style(
        index,
        start,
        line,
        spans,
        carets,
        Some(editor),
        dark,
        editor_font(),
    )
}

pub(crate) fn code_block_line_row(
    index: usize,
    start: usize,
    line: &str,
    spans: &[Span],
    carets: &[(usize, bool)],
    editor: Option<&SqlEditor>,
    dark: bool,
    system_mono: bool,
) -> El {
    let font = if system_mono {
        editor_font().family(rune::tok::Family::SystemMono)
    } else {
        editor_font()
    };
    line_row_with_style(index, start, line, spans, carets, editor, dark, font)
}

fn line_row_with_style(
    index: usize,
    start: usize,
    line: &str,
    spans: &[Span],
    carets: &[(usize, bool)],
    editor: Option<&SqlEditor>,
    dark: bool,
    font: TextStyle,
) -> El {
    let mut row = row().key(format!("sql-line-{index}")).h(18.0);
    let Some(editor) = editor else {
        // A fresh read-only block has no visible selection, caret or IME.
        // Preserve the same line key, empty-line geometry and clipped spans
        // without allocating the editor's per-line selection edges.
        return if line.is_empty() {
            row
        } else {
            row.child(slice_text(line, start, 0, line.len(), spans, font))
        };
    };
    let end = start + line.len();
    let mut here: Vec<(usize, bool)> = carets
        .iter()
        .copied()
        .filter(|(at, _)| *at >= start && *at <= end)
        .collect();
    here.sort_by_key(|(at, _)| *at);
    here.dedup_by_key(|(at, _)| *at);
    let selected = editor.selection().ranges();
    let append = |mut row: El, from: usize, to: usize| {
        let mut edges = vec![from, to];
        for sel in selected {
            for edge in [sel.from(), sel.to()]
                .into_iter()
                .filter_map(|edge| edge.checked_sub(start))
            {
                if edge > from && edge < to && line.is_char_boundary(edge) {
                    edges.push(edge);
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        for pair in edges.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let mut fragment = slice_text(line, start, a, b, spans, font);
            if selected
                .iter()
                .any(|sel| sel.from() <= start + a && start + b <= sel.to())
            {
                fragment = fragment
                    .key(format!("sql-selected-{index}-{a}"))
                    .fill(palette::editor_selection_bg(dark));
            }
            row = row.child(fragment);
        }
        row
    };
    let mut cursor = 0usize;
    for (at, is_main) in here {
        let rel = at - start;
        if rel > cursor {
            row = append(row, cursor, rel);
        }
        if is_main {
            if let Some(composed) = editor.composition() {
                let underline = palette::editor_composition_underline(dark);
                row = row.child(
                    text(composed)
                        .font(font)
                        .spans(vec![Span::new(0, composed.len()).underline(underline)]),
                );
            }
            if editor.focused() {
                row = row.child(caret(true, dark));
            }
        } else {
            row = row.child(caret(false, dark));
        }
        cursor = rel;
    }
    if cursor < line.len() {
        row = append(row, cursor, line.len());
    }
    row
}

fn slice_text(
    line: &str,
    abs: usize,
    from: usize,
    to: usize,
    spans: &[Span],
    font: TextStyle,
) -> El {
    let local: Vec<Span> = spans
        .iter()
        .filter_map(|span| clip_span(span, abs + from, abs + to))
        .collect();
    text(&line[from..to]).font(font).spans(local)
}

fn clip_span(span: &Span, abs_from: usize, abs_to: usize) -> Option<Span> {
    let lo = (span.start as usize).max(abs_from);
    let hi = (span.end as usize).min(abs_to);
    if lo >= hi {
        return None;
    }
    let mut out = Span::new(lo - abs_from, hi - abs_from);
    out.color = span.color;
    out.italic = span.italic;
    out.weight = span.weight;
    Some(out)
}

fn caret(main: bool, dark: bool) -> El {
    let fill = palette::editor_caret_fill(main, dark);
    let bar = col().w(2.0).h(16.0).fill(fill);
    if main {
        bar.key("sql-caret").ime_cursor()
    } else {
        bar
    }
}

/// Split a document into `(byte_offset, line)` pairs for row rendering.
pub fn split_lines(doc: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, byte) in doc.bytes().enumerate() {
        if byte == b'\n' {
            out.push((start, &doc[start..i]));
            start = i + 1;
        }
    }
    out.push((start, &doc[start..]));
    out
}
