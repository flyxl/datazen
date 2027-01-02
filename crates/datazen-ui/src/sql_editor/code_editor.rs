use crate::ui::layout::Flexible;
use rune::{col, Caret, El, Key, KeyEvent, TextEdit, TextStyle, Tx};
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

    pub(crate) fn apply_query_paste_in(&mut self, plan: crate::native_editor_features::PasteInEdit) -> bool {
        if self.composition().is_some()
            || self.doc().get(plan.range.clone()).is_none_or(|original| original == plan.insertion.as_str())
            || plan.range.start.checked_add(plan.insertion.len()) != Some(plan.caret)
        {
            return false;
        }
        self.push_history();
        self.apply_change(plan.range.start, plan.range.end, &plan.insertion);
        self.set_main_caret(plan.caret);
        self.bound_document();
        true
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
        if self.document.has_history() {
            let mut before = self.document.clone();
            before.undo();
            self.document.clear_history();
            let after =
                std::mem::replace(&mut self.document.text, std::mem::take(&mut before.text));
            if let Some(phrase) = repeated_insert(self.doc(), &after, &self.selection) {
                self.commit(phrase);
                self.bound_document();
                self.refresh_completion_sources(true);
                return;
            }
            let (from, old_end, new_end) = changed_range(self.doc(), &after);
            let previous = std::mem::replace(&mut self.document.text, after);
            self.accept_native_splice(previous, from, old_end, new_end - from);
        }
        self.field_selection();
        self.refresh_completion_sources(true);
    }
}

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
    if state.query.active_editor.sql.composition().is_some() {
        return ev.key == Key::Tab || matches!(&ev.key, Key::Text(s) if s == " ");
    }
    if matches!(ev.key, Key::Up | Key::Down)
        && !state.query.active_editor.sql.has_completion()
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
        state.query.active_editor.sql.bound_document();
    }
    handled
}

pub(crate) fn query_panel(state: &AppState, ink: rune::Color, dark: bool) -> El {
    let editor = &state.query.active_editor.sql;
    let preferences = state.editor_preferences();
    let size = preferences.font_size as f32;
    let style = TextStyle::new(size, 400.0)
        .family(super::query_font_family(preferences.font_family))
        .lh(size * QUERY_EDITOR_LINE_HEIGHT_SCALE);
    let theme = preferences.syntax_theme;
    let palette = super::SyntaxPalette::live(theme, dark);
    let mut adjusted;
    let display = if editor.bound_selection.as_ref() == Some(&editor.selection) {
        &editor.document
    } else {
        adjusted = editor.document.clone();
        write_selection(&mut adjusted, &editor.selection);
        &adjusted
    };
    let viewport = state.query_editor_viewport();
    let context_owner = viewport.clone();
    let focus_identity = editor.identity.clone();
    let wrap = state.native_editor_soft_wrap_policy() == Some(true);
    let wrapped = wrap
        .then(|| rune::memo::window_layout_with("code-pane/input", |rect| rect[2]))
        .flatten()
        .filter(|width| width.is_finite() && *width > 0.0)
        .map(|width| rune::text::measure_lines(editor.doc(), style, Some(width)));
    let lines = wrapped.as_deref();
    let gutter =
        super::compact_gutter::GutterPlan::build(editor.doc(), style, editor.main_head(), lines);
    let window = super::find_paint::FindPaint::field_window(editor, style, wrap, lines);
    let regex = state.desktop.supports_native_query_regex();
    let (marks, probe) = if editor.find_regex && regex {
        super::regex_paint::mounted(editor, viewport.as_ref(), window, dark)
    } else {
        (
            window.and_then(|w| super::find_paint::FindPaint::for_window(editor, w, dark)),
            None,
        )
    };
    let rows = query_editor_rows(gutter.field_rows, style);
    let gutter_width = gutter.width;
    let field_width = rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[2])
        .filter(|width| width.is_finite() && *width > gutter_width)
        .map(|width| width - gutter_width);
    let mut field = CodeEditor::new(display)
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
        .on_edit(|s: &mut AppState| s.query.active_editor.sql.bound_document())
        .on_key(key)
        .on_input_selection(|s: &mut AppState, _| {
            s.cancel_paste_in();
            let main = s.query.active_editor.sql.selection.main();
            if (main.anchor, main.head) != (s.query.active_editor.sql.document.anchor, s.query.active_editor.sql.document.focus) {
                s.query.active_editor.sql.completion_close();
            }
            s.query.active_editor.sql.field_selection();
            s.cancel_query_regex();
        })
        .on_change(|s: &mut AppState, _| {
            s.cancel_paste_in();
            s.query.active_editor.sql.field_changed();
        })
        .on_input_paste(move |s: &mut AppState, content, tx| {
            s.cancel_paste_in();
            if s.query.active_editor.sql.composition().is_some() {
                if let Some(viewport) = s.query_editor_viewport() {
                    viewport.restore(tx, wrap);
                }
                return true;
            }
            s.query.active_editor.sql.insert(content.text());
            s.query.active_editor.sql.bound_document();
            true
        })
        .on_focus_change(move |s: &mut AppState, focused, _| {
            if !std::rc::Rc::ptr_eq(&focus_identity, &s.query.active_editor.sql.identity) {
                return;
            }
            s.query.active_editor.sql.focused = focused;
            if !focused { s.cancel_paste_in(); }
            if focused {
                s.query.active_editor.results.focused = false;
            }
        })
        .on_secondary_press(move |s: &mut AppState, point, _| {
            if context_owner
                .as_ref()
                .is_some_and(|v| v.owns_current_query(s))
                && s.query.active_editor.sql.composition().is_none()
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
    let gutter = gutter.render(style, QUERY_EDITOR_MIN_ROWS, &kit);
    let field = crate::ui::layout::full_row("query-code-editor-layout")
        .items_start()
        .child(gutter)
        .child(field);
    let scroller = col()
        .w_full()
        .flex_height()
        .scroll(rune::ScrollSpec::default())
        .child(field);
    let scroller = match &viewport {
        Some(v) => v.track(scroller, wrap),
        None => scroller,
    };
    let body = col()
        .key("sql-editor-scroll")
        .on_drop_files(crate::app::dropped_sql::drop_files)
        .w_full()
        .flex_height()
        .on_background_press(|s: &mut AppState, tx: &mut rune::Tx| {
            s.query.active_editor.results.focused = false;
            s.query.active_editor.sql.focus();
            tx.focus(super::QUERY_EDITOR, false);
        })
        .child(scroller);
    let mut panel = crate::ui::layout::full_column("sql-editor")
        .h_full()
        .min_h(120.0);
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
        panel = panel.child(super::find_dock::panel(editor, ink, dark, viewport, regex));
    }
    if let Some(bg) = palette.background {
        panel.fill(bg)
    } else {
        panel
    }
}

fn query_editor_rows(rows: usize, style: TextStyle) -> usize {
    let Some(viewport_height) = rune::memo::window_layout_with("sql-editor-scroll", |rect| rect[3])
    else {
        return QUERY_EDITOR_MIN_ROWS;
    };
    let natural_height = rows.max(QUERY_EDITOR_MIN_ROWS) as f32 * style.line_px() + 16.0;
    if natural_height <= viewport_height {
        ((viewport_height - 16.0).max(0.0) / style.line_px()).ceil() as usize
    } else {
        QUERY_EDITOR_MIN_ROWS
    }
    .max(QUERY_EDITOR_MIN_ROWS)
}

pub(crate) fn completion_overlay(
    state: &AppState,
    cx: &rune::Cx<AppState>,
    ink: rune::Color,
    dark: bool,
) -> Option<El> {
    if !state.catalog_completion_current() || !state.query.active_editor.sql.has_completion() {
        return None;
    }
    let [x, y, _, caret_height] = cx.caret(super::QUERY_EDITOR)?;
    let [vx, vy, vw, vh] = rune::memo::window_layout_with("sql-editor-scroll", |r| r)?;
    if y + caret_height < vy || y >= vy + vh {
        return None;
    }
    let size = state.editor_font_size() as f32;
    let height = state.query.active_editor.sql.completion_items().len() as f32 * size * 1.4;
    let top = if y + caret_height + height <= vy + vh {
        y + caret_height
    } else {
        (y - height).max(vy)
    };
    let wide = state.query.active_editor.sql.completion_scope().is_some()
        || (0..state.query.active_editor.sql.completion_items().len())
            .any(|i| state.query.active_editor.sql.completion_detail(i).is_some());
    let width = if wide { 360.0 } else { 170.0 };
    let left = x.clamp(vx, (vx + vw - width).max(vx));
    Some(
        super::view::completion_list(&state.query.active_editor.sql, ink, dark, size, size * 1.4).pin(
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

#[cfg(test)]
mod ownership_tests;
