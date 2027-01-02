#[cfg(test)]
use crate::sql_editor::SqlEditor;
use crate::sql_editor::{
    code_block_line_row, editor_font, highlight_code_block, highlight_sql, split_lines,
    SyntaxPalette,
};
use datazen_ui_api::SqlSyntaxTheme;
use rune::{col, row, text, Align, Color, El, Span};

fn gutter_bg(dark: bool) -> Color {
    let hex = if dark { "#111827" } else { "#f1f5f9" };
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn gutter_fg(dark: bool) -> Color {
    let hex = if dark { "#9ca3af" } else { "#64748b" };
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

fn gutter_rule(dark: bool) -> Color {
    let hex = if dark { "#374151" } else { "#cbd5e1" };
    rune::color::hex(hex).unwrap_or(Color::WHITE)
}

pub fn read_only_sql_code_block(doc: &str, syntax_theme: Option<SqlSyntaxTheme>, dark: bool) -> El {
    #[cfg(test)]
    {
        build_surface(doc, syntax_theme, None, dark)
    }
    #[cfg(not(test))]
    {
        build_surface(doc, syntax_theme, dark)
    }
}

fn build_surface(
    doc: &str,
    syntax_theme: Option<SqlSyntaxTheme>,
    #[cfg(test)] editor: Option<&SqlEditor>,
    dark: bool,
) -> El {
    let syntax = syntax_theme.map(|theme| {
        (
            SyntaxPalette::code_block(theme, dark),
            SyntaxPalette::code_block_names(theme, dark),
        )
    });
    let mut spans = vec![Span::new(0, doc.len()).color(
        syntax
            .and_then(|(palette, _)| palette.foreground)
            .unwrap_or_else(|| crate::ui::theme::colors(dark).fg),
    )];
    spans.extend(match syntax {
        Some((palette, names)) => highlight_code_block(doc, palette, names),
        None => highlight_sql(doc, dark),
    });
    #[cfg(test)]
    let carets: Vec<(usize, bool)> = editor
        .map(|editor| {
            editor
                .selection()
                .ranges()
                .iter()
                .enumerate()
                .map(|(i, sel)| (sel.head, i == editor.selection().main_index()))
                .collect()
        })
        .unwrap_or_default();
    #[cfg(test)]
    let carets = carets.as_slice();
    #[cfg(not(test))]
    let carets: &[(usize, bool)] = &[];
    #[cfg(not(test))]
    let editor = None;

    let lines = split_lines(doc);
    let digits = lines.len().to_string().len() as f32;
    let mut gutters = col()
        .key("sql-code-block-gutters")
        .w((digits * 8.0 + 8.0).max(20.0) + 1.0)
        .sticky_left(0.0)
        .fill(gutter_bg(dark))
        .border_sides([0.0, 1.0, 0.0, 0.0], gutter_rule(dark))
        .pr(3.0)
        .py(12.0);
    for (index, _) in lines.iter().enumerate() {
        gutters = gutters.child(
            text((index + 1).to_string())
                .key(format!("sql-code-block-gutter-{index}"))
                .font(if syntax.is_some() {
                    editor_font().family(rune::tok::Family::SystemMono)
                } else {
                    editor_font()
                })
                .h(18.0)
                .color(gutter_fg(dark))
                .align(Align::End),
        );
    }

    let mut content = col().key("sql-code-block-content").pl(6.0).py(12.0);
    for (index, (start, line)) in lines.iter().enumerate() {
        content = content.child(code_block_line_row(
            index,
            *start,
            line,
            &spans,
            carets,
            editor,
            dark,
            syntax.is_some(),
        ));
    }

    crate::ui::layout::full_row("sql-code-block")
        .h_full()
        .scroll_xy()
        .child(row().child(gutters).child(content))
}

#[cfg(test)]
#[path = "sql_code_block/borrowed_tests.rs"]
pub(crate) mod borrowed_tests;
