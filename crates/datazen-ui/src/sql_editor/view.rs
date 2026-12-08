use rune::{El, Ime, Key, KeyEvent, Span, TextEdit, TextStyle, Tx, col, row, text};

use crate::ui::palette;

use super::find_paint::FindPaint;
use super::highlight::highlight_with_palette;
use super::syntax_theme::SyntaxPalette;
use super::model::SqlEditor;

/// The current Native editing surface scrolls long lines horizontally.
/// React enables soft wrap; it needs shared render/caret geometry and is not
/// approximated by independently wrapping the text fragments here.
pub const EDITOR_SURFACE_WIDTH: f32 = 2800.0;
const SQL_BODY_PADDING: f32 = 12.0;
const DEFAULT_SIZE: f32 = datazen_ui_api::DEFAULT_EDITOR_FONT_SIZE as f32;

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

/// The editor page: a scroll view of unwrapped lines. Not a `text_input`.
pub fn panel(editor: &SqlEditor, ink: rune::Color, muted: rune::Color, dark: bool) -> El {
    panel_with_completion_scope(
        editor, ink, muted, dark, editor.completion_scope().is_none(), None, false,
        datazen_ui_api::DEFAULT_EDITOR_FONT_SIZE,
        datazen_ui_api::EditorFontFamily::Bundled,
        datazen_ui_api::SqlSyntaxTheme::DEFAULT,
        false,
    )
}

pub(crate) fn panel_with_completion_scope(
    editor: &SqlEditor, ink: rune::Color, _muted: rune::Color, dark: bool,
    completion_current: bool,
    viewport: Option<crate::query_editor_tabs::QueryEditorViewport>,
    supports_regex: bool,
    font_size: u32,
    font_family: datazen_ui_api::EditorFontFamily,
    syntax_theme: datazen_ui_api::SqlSyntaxTheme,
    _soft_wrap_enabled: bool,
) -> El {
    let size = font_size as f32;
    let row_height = size * 1.4;
    let caret_height = size * (16.0 / DEFAULT_SIZE);
    let completion_height = size * (18.0 / DEFAULT_SIZE);
    let font = TextStyle::new(size, 400.0).family(query_font_family(font_family));
    let syntax = SyntaxPalette::live(syntax_theme, dark);
    let spans = highlight_with_palette(editor.doc(), syntax);
    let document_ink = syntax.foreground.unwrap_or(ink);
    let carets: Vec<(usize, bool)> = editor
        .selection
        .ranges()
        .iter()
        .enumerate()
        .map(|(i, sel)| (sel.head, i == editor.selection().main_index()))
        .collect();
    let main_head = editor.main_head();
    let lines = split_lines(editor.doc());
    let popup_height = completion_height * editor.completion_items().len() as f32;
    let popup_after = if completion_current && popup_height > 0.0 {
        Some(lines.partition_point(|(start, _)| *start <= main_head) as f32 * row_height)
    } else {
        None
    };
    let window = FindPaint::window(editor, viewport.as_ref(), &lines, row_height,
        SQL_BODY_PADDING, popup_after.map(|after| (after, popup_height)));
    let (find, mark_probe) = if editor.find_regex && supports_regex {
        super::regex_paint::mounted(editor, viewport.as_ref(), window, dark)
    } else {
        (window.and_then(|w| FindPaint::for_window(editor, w, dark)), None)
    };
    let gutter_width =
        13.0 + size * (8.0 / DEFAULT_SIZE) * (lines.len().max(1).ilog10() + 1) as f32;
    let (gutter_bg, gutter_ink, gutter_edge) = palette::sql_editor_gutter(dark);
    let mut gutter = col()
        .key("sql-editor-gutter")
        .w(gutter_width)
        .py(SQL_BODY_PADDING)
        .sticky_left(0.0)
        .fill(gutter_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], gutter_edge);
    let mut doc = col()
        .key("sql-editor-field")
        .w(EDITOR_SURFACE_WIDTH)
        .min_h(300.0)
        .py(SQL_BODY_PADDING);
    for (n, (start, line)) in lines.into_iter().enumerate() {
        gutter = gutter.child(
            row()
                .key(format!("sql-gutter-line-{n}"))
                .h(row_height)
                .w_full()
                .px(6.0)
                .center_y()
                .justify_end()
                .child(
                    text((n + 1).to_string())
                        .key(format!("sql-gutter-number-{n}"))
                        .font(font)
                        .color(gutter_ink),
                ),
        );
        doc = doc.child(line_row_with_style(
            n, start, line, &spans, &carets, editor, dark,
            LineStyle {
                font, height: row_height, caret_height, ink: Some(document_ink),
                selection: syntax.selection, find: find.as_ref(),
            },
        ));
        if completion_current && !editor.completion_items().is_empty()
            && main_head >= start
            && main_head <= start + line.len()
        {
            gutter = gutter.child(col().h(completion_height * editor.completion_items().len() as f32));
            doc = doc.child(completion_list(editor, ink, dark, size, completion_height));
        }
    }
    let sheet = row().key("sql-editor-sheet").child(gutter).child(doc);
    #[cfg(datazen_native_query_soft_wrap)]
    let (sheet, wrapped) = match viewport.as_ref().filter(|_| _soft_wrap_enabled).and_then(|owner| super::wrap_preview::mounted_sheet(
        editor, owner, &spans, font, document_ink, gutter_width, gutter_bg, gutter_ink, dark,
    )) {
        Some(sheet) => (sheet, true),
        None => (sheet, false),
    };
    let scroller = col().key("sql-editor-scroll").w_full().grow(1.0).min_h(0.0);
    #[cfg(datazen_native_query_soft_wrap)]
    let scroller = if wrapped {
        // Horizontal scrolling measures its children at natural width;
        // w_full there is only a minimum. Only the wrapped authored sheet
        // needs the real viewport width as a bound when shaped.
        scroller.scroll(rune::ScrollSpec { stick_bottom: false })
    } else {
        scroller.scroll_xy()
    };
    #[cfg(not(datazen_native_query_soft_wrap))]
    let scroller = scroller.scroll_xy();
    let (doc, scroll) = match &viewport {
        Some(viewport) => (
            col().key(viewport.anchor.clone()).child(sheet),
            Some(viewport.offset.clone()),
        ),
        None => (sheet, None),
    };
    let context_owner = viewport.clone();
    let panel = col()
        .key("sql-editor")
        .w_full()
        .h_full()
        .min_h(120.0)
        .child(
            {
                let body = col()
                    .key("sql-editor-body")
                    .w_full()
                    .grow(1.0)
                    .min_h(60.0);
                if let Some(background) = syntax.background { body.fill(background) } else { body }
            }
                // The numbered sheet can be shorter than the idle canvas.
                // Keep the gutter chrome visible to the viewport's bottom
                // without padding the document or changing scroll offsets.
                .child(
                    col()
                        .key("sql-editor-gutter-track")
                        .pin(Some(0.0), Some(0.0), None, Some(0.0))
                        .w(gutter_width)
                        .fill(gutter_bg)
                        .border_sides([0.0, 1.0, 0.0, 0.0], gutter_edge),
                )
                .child(
                    scroller
                        .focusable(true)
                        .on_secondary_press(move |s: &mut crate::AppState, point: rune::PointerPress, _: &mut rune::Tx| {
                            if context_owner.as_ref().is_some_and(|owner| owner.owns_current_query(s))
                                && s.sql.composition().is_none()
                            {
                                s.open_query_document_context(point);
                            }
                        })
                        .on_key(focused_query_canvas_key)
                        .on_scroll_offset(move |at| {
                            if let Some(scroll) = &scroll { scroll.set(at.offset); }
                        })
                        .on_press_tx(|state: &mut crate::AppState, tx| {
                            // Even a click that leaves the caret unchanged retires
                            // an unanswered Find/Replace command from the dock.
                            #[cfg(datazen_native_query_soft_wrap)]
                            super::wrap_preview::reset_vertical_goal(&mut state.sql);
                            state.cancel_query_regex();
                            // Take the actual editor focus back from other fields/results.
                            state.result_focused = false;
                            state.sql.goto_lease = None;
                            state.sql.focus();
                            tx.focus("sql-editor-scroll", false);
                        })
                        .child(doc),
                ),
        );
    let panel = if let Some(probe) = mark_probe { panel.child(probe) } else { panel };
    if editor.goto_lease.is_some() && viewport.is_some() {
        panel.child(super::goto_line::panel(editor, document_ink, dark))
    } else if editor.find_open {
        panel.child(super::find_dock::panel(editor, document_ink, dark, viewport, supports_regex))
    } else {
        panel
    }
}

pub(super) fn focused_query_canvas_key(state: &mut crate::AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    #[cfg(datazen_native_query_soft_wrap)]
    if !tx.focus_within("query-code-editor") && state.native_editor_soft_wrap_policy() == Some(true)
        && super::wrap_preview::vertical_key(state, ev, tx)
    {
        return true;
    }

    // The active snippet owns Tab before ordinary completion. Preserve Rune
    // focus traversal when no snippet stop, prefix or completion applies.
    // This focused callback runs before Rune traverses, unlike the app fallback.
    if ev.key == Key::Tab
        && (ev.mods == rune::Mods::default()
            || ev.mods == (rune::Mods { shift: true, ..rune::Mods::default() }))
        && super::query_canvas_focused(tx)
        && state.sql.focused()
        && !state.result_focused
        && state.connect_loading.is_none()
        && state.query_snippet_menu_owner().is_none()
        && state.snippet_edit_owner().is_some()
        && state.query_editor_matches_connection()
        && state.catalog_completion_current()
        && (super::builtin_snippets::step(&mut state.sql, ev.mods.shift)
            || (!ev.mods.shift && (super::builtin_snippets::expand_select_all(&mut state.sql)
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
        && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo
    {
        // Don't turn an IME's composition-space into a document edit or a
        // generic press; Commit still reaches the existing IME handler.
        if state.sql.composition().is_some() {
            return true;
        }
        state.result_focused = false;
        state.sql.focus();
        return crate::app_key(state, ev, tx);
    }
    super::goto_line::open_key(state, ev, tx) || super::find_dock::canvas_key(state, ev, tx)
}

/// The completion list, drawn in the canvas below the caret line.
pub(super) fn completion_list(
    editor: &SqlEditor, ink: rune::Color, dark: bool, size: f32, row_height: f32,
) -> El {
    let bg = palette::editor_bg(dark);
    let sel_bg = palette::editor_selection_bg(dark);
    let detailed = (0..editor.completion_items().len()).any(|index| editor.completion_detail(index).is_some());
    let mut list = col()
        .key("sql-completion")
        .w(if editor.completion_scope().is_some() || detailed { 360.0 } else { 170.0 })
        .radius(6.0)
        .fill(bg);
    for (index, item) in editor.completion_items().iter().enumerate() {
        let selected = index == editor.completion_selected();
        let scope = editor.completion_scope().cloned();
        let alias_serial = editor.alias_completion_serial();
        let label = item.clone();
        let identity = editor.identity.clone();
        let mut option = row()
            .key(format!("sql-completion-item-{index}"))
            .w_full()
            .h(row_height)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .fill(if selected { sel_bg } else { bg })
            .child(text(item.clone()).font(TextStyle::new(size, 400.0)).color(ink));
        if let Some(detail) = editor.completion_detail(index) {
            option = option.help(detail.to_owned()).child(
                text(detail.to_owned())
                    .key(format!("sql-completion-detail-{index}"))
                    .font(TextStyle::new((size - 1.0).max(10.0), 400.0))
                    .color(ink.alpha(0.75))
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        }
        list = list.child(
            option.on_press_tx(move |state: &mut crate::AppState, tx| {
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
                }),
        );
    }
    list
}

/// A plain document surface: the editor's model and IME caret, but no SQL
/// highlighting — for workflow YAML and other non-SQL text.
pub fn plain_panel(editor: &SqlEditor, ink: rune::Color, muted: rune::Color, dark: bool) -> El {
    let carets: Vec<(usize, bool)> = editor
        .selection
        .ranges()
        .iter()
        .enumerate()
        .map(|(i, sel)| (sel.head, i == editor.selection().main_index()))
        .collect();
    let mut doc = col().key("yaml-editor-field").w(EDITOR_SURFACE_WIDTH).min_h(160.0);
    for (n, (start, line)) in split_lines(editor.doc()).into_iter().enumerate() {
        doc = doc.child(line_row(n, start, line, &[], &carets, editor, dark));
    }
    col()
        .key("yaml-editor")
        .w_full()
        .h(220.0)
        .gap(4.0)
        .child(
            text("YAML · Command+Z undoes".to_owned())
                .font(rune::tok::type_::LABEL)
                .color(muted),
        )
        .child(
            col()
                .key("yaml-editor-scroll")
                .w_full()
                .h(180.0)
                .scroll_xy()
                .radius(8.0)
                .on_press(|state: &mut crate::AppState| state.workflow_yaml.focus())
                .child(doc),
        )
        .child(text(" ".to_owned()).w(0.0).h(0.0).color(ink))
}

#[derive(Clone, Copy)]
struct LineStyle<'a> {
    font: TextStyle,
    height: f32,
    caret_height: f32,
    ink: Option<rune::Color>,
    selection: Option<rune::Color>,
    find: Option<&'a FindPaint>,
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
    line_row_with_style(index, start, line, spans, carets, editor, dark,
        LineStyle { font: editor_font(), height: 18.0, caret_height: 16.0, ink: None, selection: None, find: None })
}

pub(crate) fn code_block_line_row(
    index: usize, start: usize, line: &str, spans: &[Span], carets: &[(usize, bool)],
    editor: &SqlEditor, dark: bool,
) -> El {
    line_row_with_style(index, start, line, spans, carets, editor, dark, LineStyle {
        font: editor_font().family(rune::tok::Family::SystemMono), height: 18.0,
        caret_height: 16.0, ink: None, selection: None, find: None,
    })
}

fn line_row_with_style(
    index: usize,
    start: usize,
    line: &str,
    spans: &[Span],
    carets: &[(usize, bool)],
    editor: &SqlEditor,
    dark: bool,
    style: LineStyle<'_>,
) -> El {
    let end = start + line.len();
    let mut here: Vec<(usize, bool)> = carets
        .iter()
        .copied()
        .filter(|(at, _)| *at >= start && *at <= end)
        .collect();
    // Keep the real main/IME caret when two directional Query selections
    // put their heads at the same position. YAML keeps its existing renderer.
    here.sort_by_key(|(at, is_main)| (*at, style.ink.is_some() && !*is_main));
    here.dedup_by_key(|(at, _)| *at);
    let mut row = row().key(format!("sql-line-{index}")).h(style.height);
    if style.ink.is_some() {
        row = row.center_y();
    }
    let selected = editor.selection().ranges();
    let append = |mut row: El, from: usize, to: usize| {
        let mut edges = vec![from, to];
        for sel in selected {
            for edge in [sel.from(), sel.to()].into_iter().filter_map(|edge| edge.checked_sub(start)) {
                if edge > from && edge < to && line.is_char_boundary(edge) {
                    edges.push(edge);
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        for pair in edges.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let mut fragment = slice_text(line, start, a, b, spans, style);
            if selected.iter().any(|sel| sel.from() <= start + a && start + b <= sel.to()) {
                fragment = fragment
                    .key(format!("sql-selected-{index}-{a}"))
                    .fill(style.selection.unwrap_or_else(|| palette::editor_selection_bg(dark)));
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
                        .font(style.font)
                        .spans(vec![Span::new(0, composed.len()).underline(underline)]),
                );
            }
            if editor.focused() {
                row = row.child(caret(true, dark, style.caret_height));
            }
        } else {
            let secondary = caret(false, dark, style.caret_height);
            row = row.child(if style.ink.is_some() {
                secondary.key(super::select_next_occurrence::secondary_caret_key(at))
            } else {
                secondary
            });
        }
        cursor = rel;
    }
    if cursor < line.len() {
        row = append(row, cursor, line.len());
    }
    row
}

fn slice_text(line: &str, abs: usize, from: usize, to: usize, spans: &[Span], style: LineStyle<'_>) -> El {
    let local: Vec<Span> = spans
        .iter()
        .filter_map(|span| clip_span(span, abs + from, abs + to, from))
        .collect();
    let mut fragment = text(&line[from..to]).font(style.font).spans(local);
    if let Some(find) = style.find {
        fragment = fragment.text_highlights(find.fragment(abs + from..abs + to));
    }
    match style.ink {
        Some(ink) => fragment.color(ink),
        None => fragment,
    }
}

pub(super) fn clip_span(span: &Span, abs_from: usize, abs_to: usize, origin: usize) -> Option<Span> {
    let lo = (span.start as usize).max(abs_from);
    let hi = (span.end as usize).min(abs_to);
    if lo >= hi {
        return None;
    }
    let mut out = Span::new(lo - abs_from + 0, hi - abs_from);
    let _ = origin;
    out.color = span.color;
    out.italic = span.italic;
    out.weight = span.weight;
    Some(out)
}

pub(super) fn caret(main: bool, dark: bool, height: f32) -> El {
    let fill = palette::editor_caret_fill(main, dark);
    let bar = col().w(2.0).h(height).fill(fill);
    if main { bar.key("sql-caret").ime_cursor() } else { bar }
}

/// Split a document into `(byte_offset, line)` pairs for row rendering.
/// Crate-visible for the workflow yaml editor's surface (T200), which
/// mounts the same rows the plain panel renders.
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

fn keyword_color(dark: bool) -> rune::Color {
    palette::code_palette(dark).keyword
}
fn string_color(dark: bool) -> rune::Color {
    palette::code_palette(dark).string
}
fn comment_color(dark: bool) -> rune::Color {
    palette::code_palette(dark).comment
}
fn number_color(dark: bool) -> rune::Color {
    palette::code_palette(dark).number
}
