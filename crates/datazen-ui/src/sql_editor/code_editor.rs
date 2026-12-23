//! Bind Rune's native query field to the SQL command model. Each tab owns its
//! TextEdit and SQL undo stack, including changes delivered by the input method.
use rune::{col, row, Caret, El, Key, KeyEvent, TextEdit, TextStyle, Tx};
use rune_kit::CodeEditor;

use super::{Sel, Selection, SqlEditor};
use crate::AppState;

const QUERY_EDITOR_MIN_ROWS: usize = 8;
const QUERY_EDITOR_LINE_HEIGHT_SCALE: f32 = 1.4;

pub(crate) fn query_canvas_focused(tx: &Tx) -> bool {
    tx.focused() == Some("sql-editor-scroll") || tx.focus_within(super::QUERY_EDITOR)
}

fn write_selection(field: &mut TextEdit, selection: &Selection) {
    let main = selection.main();
    field.set_carets(
        Caret::selection(main.anchor, main.head),
        selection
            .ranges()
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != selection.main)
            .map(|(_, s)| Caret::selection(s.anchor, s.head)),
    );
}

impl SqlEditor {
    fn bound_document(&mut self) -> &mut TextEdit {
        if self.bound_selection.as_ref() != Some(&self.selection) {
            write_selection(&mut self.document, &self.selection);
            self.bound_selection = Some(self.selection.clone());
        }
        &mut self.document
    }

    fn field_selection(&mut self) {
        let carets = self.document.carets();
        let ranges = carets
            .into_iter()
            .map(|c| Sel {
                anchor: c.anchor,
                head: c.focus,
            })
            .collect();
        self.selection = Selection { ranges, main: 0 };
        self.bound_selection = Some(self.selection.clone());
        self.preferred_columns.clear();
        self.keep_bracket_closers_on_main_line();
    }

    fn field_changed(&mut self) {
        // The native event has already applied the edit. Transfer its undo
        // step into the same history that formatting and SQL commands use.
        if self.document.has_history() {
            let mut before = self.document.clone();
            before.undo();
            self.document.clear_history();
            let after =
                std::mem::replace(&mut self.document.text, std::mem::take(&mut before.text));
            // Rune applies a committed phrase to every caret. SQL's IME contract
            // replaces only the main range and maps the parked carets through it.
            // Keyboard text, paste and command edits already use the SQL path.
            if let Some(phrase) = repeated_insert(self.doc(), &after, &self.selection) {
                self.commit(phrase);
                self.bound_document();
                self.refresh_completion_sources(true);
                return;
            }
            let (from, old_end, new_end) = changed_range(self.doc(), &after);
            self.push_history();
            self.splice_doc(from, old_end, &after[from..new_end]);
        }
        self.field_selection();
        self.refresh_completion_sources(true);
    }
}

/// Recover the single phrase from a native replacement at each selected range.
fn repeated_insert<'a>(before: &str, after: &'a str, selection: &Selection) -> Option<&'a str> {
    if selection.len() < 2 {
        return None;
    }
    let mut ranges = selection.ranges.clone();
    ranges.sort_unstable_by_key(Sel::from);
    let mut old = 0;
    let mut new = 0;
    let removed: usize = ranges.iter().map(|r| r.to() - r.from()).sum();
    let added = after
        .len()
        .checked_add(removed)?
        .checked_sub(before.len())?;
    if added == 0 || added % ranges.len() != 0 {
        return None;
    }
    let length = added / ranges.len();
    let first = ranges.first()?.from();
    let phrase = after.get(first..first.checked_add(length)?)?;
    for range in ranges {
        let gap = before.get(old..range.from())?;
        new += gap.len();
        if after.get(new - gap.len()..new)? != gap || after.get(new..new + length)? != phrase {
            return None;
        }
        new += length;
        old = range.to();
    }
    (after.get(new..)? == before.get(old..)?).then_some(phrase)
}

/// Keep SQL snippet stops and tracked bracket closers outside a native IME edit.
fn changed_range(before: &str, after: &str) -> (usize, usize, usize) {
    let start = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = before[start..]
        .chars()
        .rev()
        .zip(after[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    (start, before.len() - suffix, after.len() - suffix)
}

fn key(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if state.sql.composition().is_some() {
        return ev.key == Key::Tab;
    }
    // Rune computes the next visual row from the actual shaped layout.
    if matches!(ev.key, Key::Up | Key::Down)
        && !state.sql.has_completion()
        && state.native_editor_soft_wrap_policy() == Some(true)
        && !ev.mods.alt
        && !ev.mods.ctrl
        && !ev.mods.cmd
        && !ev.mods.logo
    {
        return false;
    }
    let handled =
        super::view::focused_query_canvas_key(state, ev, tx) || crate::app_key(state, ev, tx);
    if handled {
        state.sql.bound_document();
    }
    handled
}

pub(crate) fn query_panel(state: &AppState, ink: rune::Color, dark: bool) -> El {
    let editor = &state.sql;
    let size = state.editor_font_size() as f32;
    let style = TextStyle::new(size, 400.0)
        .family(super::query_font_family(state.editor_font_family()))
        .lh(size * QUERY_EDITOR_LINE_HEIGHT_SCALE);
    let theme = state.sql_syntax_theme();
    let palette = super::SyntaxPalette::live(theme, dark);
    let mut display = editor.document.clone();
    if editor.bound_selection.as_ref() != Some(&editor.selection) {
        write_selection(&mut display, &editor.selection);
    }
    let viewport = state.query_editor_viewport();
    let context_owner = viewport.clone();
    let focus_identity = editor.identity.clone();
    let wrap = state.native_editor_soft_wrap_policy() == Some(true);
    let window = super::find_paint::FindPaint::field_window(editor, style, wrap);
    let regex = state.desktop.supports_native_query_regex();
    let (marks, probe) = if editor.find_regex && regex {
        super::regex_paint::mounted(editor, viewport.as_ref(), window, dark)
    } else {
        (
            window.and_then(|w| super::find_paint::FindPaint::for_window(editor, w, dark)),
            None,
        )
    };
    let rows = query_editor_rows(editor.doc(), style, wrap);
    let gutter_width = super::compact_gutter::width(editor.doc(), style);
    let field_width = rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[2])
        .filter(|width| width.is_finite() && *width > gutter_width)
        .map(|width| width - gutter_width);
    let mut field = CodeEditor::new(&display)
        .label("SQL")
        .language("sql")
        .plain()
        .style(style)
        .highlight_spans(move |sql| super::highlight_with_palette(sql, palette))
        .highlight_key((theme.id(), dark))
        .line_numbers(false)
        .wrap(wrap)
        .rows(rows)
        .width(field_width)
        .auto_indent(false)
        .indent_with_tab(false)
        .reveal_caret_on_focus(true)
        .on_edit(|s: &mut AppState| s.sql.bound_document())
        .on_key(key)
        .on_input_selection(|s: &mut AppState, _| {
            let main = s.sql.selection.main();
            if (main.anchor, main.head) != (s.sql.document.anchor, s.sql.document.focus) {
                s.sql.completion_close();
            }
            s.sql.field_selection();
            s.cancel_query_regex();
        })
        .on_change(|s: &mut AppState, _| s.sql.field_changed())
        .on_input_paste(|s: &mut AppState, content, tx| {
            if s.sql.composition().is_some() {
                if let Some(viewport) = s.query_editor_viewport() {
                    let [x, y] = viewport.offset.get();
                    tx.scroll_to_x(viewport.horizontal_scroll_key(), x);
                    tx.scroll_to_y(viewport.anchor, y);
                }
                return true;
            }
            s.sql.insert(content.text());
            s.sql.bound_document();
            true
        })
        .on_focus_change(move |s: &mut AppState, focused, _| {
            if !std::rc::Rc::ptr_eq(&focus_identity, &s.sql.identity) {
                return;
            }
            s.sql.focused = focused;
            if focused {
                s.result_focused = false;
            }
        })
        .on_secondary_press(move |s: &mut AppState, point, _| {
            if context_owner
                .as_ref()
                .is_some_and(|v| v.owns_current_query(s))
                && s.sql.composition().is_none()
            {
                s.open_query_document_context(point);
            }
        });
    if let Some(marks) = marks {
        field = field.spans(marks.spans().collect::<Vec<_>>());
    }
    if let Some(color) = palette.selection {
        field = field.selection_color(color);
    }
    let mut kit = crate::ui::kit::kit(dark).clone();
    kit.c.text_base = palette.foreground.unwrap_or(ink);
    let field = field.build(&kit).key(super::QUERY_EDITOR);
    let gutter = super::compact_gutter::build(
        editor.doc(),
        editor.main_head(),
        style,
        wrap,
        QUERY_EDITOR_MIN_ROWS,
        &kit,
    );
    let field = row()
        .key("query-code-editor-layout")
        .w_full()
        .items_start()
        .child(gutter)
        .child(field);
    if !wrap {
        if let Some(v) = &viewport {
            let left = |key| rune::memo::window_layout_in_with(&v.anchor, key, |r| r[0]);
            let editor_path = format!("query-code-editor-layout/{}/body/", super::QUERY_EDITOR);
            if let (Some(frame), Some(content)) = (
                left(&format!("{editor_path}scroll-x")),
                left(&format!("{editor_path}code-pane")),
            ) {
                v.offset
                    .set([(frame - content).max(0.0), v.offset.get()[1]]);
            }
        }
    }
    let offset = viewport.as_ref().map(|v| v.offset.clone());
    let scroller = col().w_full().grow(1.0).min_h(0.0);
    let scroller = if let Some(v) = &viewport {
        scroller.key(v.anchor.clone())
    } else {
        scroller
    };
    let scroller = scroller
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .on_scroll_offset(move |at| {
            if let Some(o) = &offset {
                o.set([o.get()[0], at.offset[1]]);
            }
        })
        .child(field);
    let body = col()
        .key("sql-editor-scroll")
        .on_drop_files(crate::app::dropped_sql::drop_files)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_background_press_tx(|s: &mut AppState, tx| {
            s.result_focused = false;
            s.sql.focus();
            tx.focus(super::QUERY_EDITOR, false);
        })
        .child(scroller);
    let mut panel = col().key("sql-editor").w_full().h_full().min_h(120.0);
    if let Some(bind_params) = super::bind_params::panel(state, dark) {
        panel = panel.child(bind_params);
    }
    panel = panel.child(body);
    if let Some(probe) = probe {
        panel = panel.child(probe);
    }
    if editor.goto_lease.is_some() {
        panel = panel.child(super::goto_line::panel(editor, ink, dark));
    } else if editor.find_open {
        panel = panel.child(super::find_dock::panel(
            editor,
            ink,
            dark,
            viewport,
            state.desktop.supports_native_query_regex(),
        ));
    }
    if let Some(bg) = palette.background {
        panel.fill(bg)
    } else {
        panel
    }
}

fn query_editor_rows(doc: &str, style: TextStyle, wrap: bool) -> usize {
    let logical_rows = doc.bytes().filter(|&byte| byte == b'\n').count() + 1;
    let Some(viewport_height) = rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[3])
    else {
        return QUERY_EDITOR_MIN_ROWS;
    };
    let rows = if wrap {
        rune::memo::window_layout_with("code-pane/input", |rect| rect[2])
            .filter(|width| width.is_finite() && *width > 0.0)
            .map(|width| {
                rune::text::measure_lines(doc, style, Some(width))
                    .len()
                    .max(1)
            })
            .unwrap_or(logical_rows)
    } else {
        logical_rows
    };
    let natural_height = rows.max(QUERY_EDITOR_MIN_ROWS) as f32 * style.line_px() + 16.0;
    if natural_height <= viewport_height {
        ((viewport_height - 16.0).max(0.0) / style.line_px()).ceil() as usize
    } else {
        QUERY_EDITOR_MIN_ROWS
    }
    .max(QUERY_EDITOR_MIN_ROWS)
}

/// Anchor completion to the actual shaped caret, including soft wraps and scrolling.
pub(crate) fn completion_overlay(
    state: &AppState,
    cx: &rune::Cx<AppState>,
    ink: rune::Color,
    dark: bool,
) -> Option<El> {
    if !state.catalog_completion_current() || !state.sql.has_completion() {
        return None;
    }
    let [x, y, _, caret_height] = cx.caret(super::QUERY_EDITOR)?;
    let [vx, vy, vw, vh] = rune::memo::window_layout_with("sql-editor-scroll", |r| r)?;
    if y + caret_height < vy || y >= vy + vh {
        return None;
    }
    let size = state.editor_font_size() as f32;
    let height = state.sql.completion_items().len() as f32 * size * 1.4;
    let top = if y + caret_height + height <= vy + vh {
        y + caret_height
    } else {
        (y - height).max(vy)
    };
    let wide = state.sql.completion_scope().is_some()
        || (0..state.sql.completion_items().len())
            .any(|i| state.sql.completion_detail(i).is_some());
    let width = if wide { 360.0 } else { 170.0 };
    let left = x.clamp(vx, (vx + vw - width).max(vx));
    Some(
        super::view::completion_list(&state.sql, ink, dark, size, size * 1.4).pin(
            Some(left),
            Some(top),
            None,
            None,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_commit_preserves_sql_multi_caret_history() {
        let mut editor = SqlEditor::from_doc("a; b;");
        editor.set_main_caret(1);
        editor.add_cursor(4);
        let selection = editor.selection.clone();
        let field = editor.bound_document();
        field.ime(&rune::Ime::Preedit("猫".into(), None, Vec::new()));
        assert_eq!(editor.composition(), Some("猫"));
        editor.bound_document().ime(&rune::Ime::Commit("猫".into()));
        editor.field_changed();
        assert_eq!(editor.doc(), "a; b猫;");
        assert_eq!(editor.main_head(), 7);
        assert_eq!(editor.extra_carets(), vec![1]);
        assert!(editor.undo());
        assert_eq!(editor.doc(), "a; b;");
        assert_eq!(editor.selection, selection);
        assert!(editor.redo());
        assert_eq!(editor.doc(), "a; b猫;");
    }

    #[test]
    fn pointer_selection_drives_sql_edits_and_native_undo() {
        let mut editor = SqlEditor::from_doc("SELECT 表;");
        let field = editor.bound_document();
        field.set_selection(10, 7);
        editor.field_selection();
        assert_eq!(editor.selected_text(), "表");
        editor.bound_document().ime(&rune::Ime::Commit("列".into()));
        editor.field_changed();
        assert_eq!(editor.doc(), "SELECT 列;");
        assert!(editor.undo());
        assert_eq!(editor.selected_text(), "表");
        assert_eq!(
            (editor.bound_document().anchor, editor.document.focus),
            (10, 7)
        );
    }
}
