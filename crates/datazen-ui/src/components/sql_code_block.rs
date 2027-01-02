
use datazen_ui_api::SqlSyntaxTheme;
use std::rc::Rc;

use rune::{col, row, text, Align, Color, El, KeyEvent, Span, Tx};

use crate::components::sql_editor::contracts::CmSqlDialect;
use crate::sql_editor::{
    code_block_line_row, editor_font, highlight_code_block, highlight_sql, on_ime as editor_on_ime,
    on_key as editor_on_key, split_lines, SqlEditor, SyntaxPalette,
};

pub fn resolve_dialect(dialect: &str) -> CmSqlDialect {
    match dialect {
        "postgresql" => CmSqlDialect::PostgreSql,
        "mysql" => CmSqlDialect::MySql,
        "mariadb" => CmSqlDialect::MariaSql,
        "sqlite" => CmSqlDialect::Sqlite,
        _ => CmSqlDialect::StandardSql,
    }
}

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

#[derive(Debug)]
pub struct SqlCodeBlockState {
    editor: SqlEditor,
    dialect: CmSqlDialect,
    syntax_preset: Option<String>,
}

impl SqlCodeBlockState {
    pub fn new(code: impl Into<String>, dialect: &str) -> Self {
        Self {
            editor: SqlEditor::from_doc(code),
            dialect: resolve_dialect(dialect),
            syntax_preset: None,
        }
    }

    pub fn doc(&self) -> &str {
        self.editor.doc()
    }

    pub fn dialect(&self) -> CmSqlDialect {
        self.dialect
    }

    pub fn editor(&self) -> &SqlEditor {
        &self.editor
    }

    pub fn set_code(&mut self, code: &str) {
        if self.editor.doc() != code {
            let focused = self.editor.focused();
            self.editor = SqlEditor::from_doc(code);
            if focused {
                self.editor.focus();
            }
        }
    }

    pub fn set_syntax_preset(&mut self, preset: Option<&str>) {
        self.syntax_preset = preset.map(str::to_owned);
    }

    pub fn syntax_preset(&self) -> Option<&str> {
        self.syntax_preset.as_deref()
    }

    pub fn focused(&self) -> bool {
        self.editor.focused()
    }

    pub fn focus(&mut self) {
        self.editor.focus();
    }

    pub fn handle_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> (bool, Option<String>) {
        let before = self.editor.doc().to_owned();
        let consumed = editor_on_key(&mut self.editor, event, tx);
        let after = self.editor.doc();
        let changed = (after != before).then(|| after.to_owned());
        (consumed, changed)
    }

    pub fn handle_ime(&mut self, event: &rune::Ime) -> (bool, Option<String>) {
        let before = self.editor.doc().to_owned();
        let consumed = editor_on_ime(&mut self.editor, event);
        let after = self.editor.doc();
        let changed = (after != before).then(|| after.to_owned());
        (consumed, changed)
    }
}

pub struct SqlCodeBlock<'a, S: 'static> {
    state: &'a SqlCodeBlockState,
    state_access: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut SqlCodeBlockState>>,
    on_change: Option<Rc<dyn Fn(&mut S, String) + 'static>>,
}

impl<'a, S: 'static> SqlCodeBlock<'a, S> {
    pub fn new(state: &'a SqlCodeBlockState) -> Self {
        Self {
            state,
            state_access: None,
            on_change: None,
        }
    }

    crate::ui::callbacks! {
        on_change(&mut S, String);
    }

    pub fn state_access(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut SqlCodeBlockState + Clone + 'static,
    ) -> Self {
        self.state_access = Some(Rc::new(access));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let editable = self.on_change.is_some() && self.state_access.is_some();
        let mut root = build_surface(
            self.state.doc(),
            self.state.syntax_preset().and_then(SqlSyntaxTheme::from_id),
            Some(&self.state.editor),
            dark,
        );
        if editable {
            if let Some(access) = self.state_access.clone() {
                let on_change = self.on_change.clone();
                let focus_access = Rc::clone(&access);
                let key_access = Rc::clone(&access);
                root = root
                    .focusable(true)
                    .on_press(move |s: &mut S| focus_access(s).focus())
                    .on_key(move |s: &mut S, event: &KeyEvent, tx: &mut Tx| {
                        let block = key_access(s);
                        let (consumed, changed) = block.handle_key(event, tx);
                        if let Some(doc) = changed {
                            if let Some(on_change) = &on_change {
                                on_change(s, doc);
                            }
                        }
                        consumed
                    });
            }
        }
        root
    }
}

pub fn read_only_sql_code_block(doc: &str, syntax_theme: Option<SqlSyntaxTheme>, dark: bool) -> El {
    build_surface(doc, syntax_theme, None, dark)
}

fn build_surface(
    doc: &str,
    syntax_theme: Option<SqlSyntaxTheme>,
    editor: Option<&SqlEditor>,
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
            &carets,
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
