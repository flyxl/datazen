
use rune::{text, Color, El, Span};

use crate::ui::kit::kit;
pub use datazen_ui_api::{Palette as SqlSyntaxPalette, SqlSyntaxPreset, SQL_SYNTAX_PRESETS};

pub fn preset_for(id: &str) -> &'static SqlSyntaxPreset {
    SqlSyntaxPreset::resolve(id)
}

pub fn background_of(palette: &SqlSyntaxPalette, dark: bool) -> Color {
    palette
        .get("background")
        .and_then(rune::color::hex)
        .or_else(|| rune::color::hex(if dark { "#1e1e1e" } else { "#ffffff" }))
        .unwrap_or(Color::WHITE)
}

pub fn foreground_of(palette: &SqlSyntaxPalette, dark: bool) -> Color {
    palette
        .get("foreground")
        .and_then(rune::color::hex)
        .or_else(|| rune::color::hex(if dark { "#d4d4d4" } else { "#000000" }))
        .unwrap_or(Color::BLACK)
}

pub fn slot_of(palette: &SqlSyntaxPalette, slot: &str, fg: Color) -> Color {
    match slot {
        "keyword" | "string" | "number" | "comment" | "operator" | "punctuation" | "typeName"
        | "propertyName" | "variableName" | "name" => {
            palette.get(slot).and_then(rune::color::hex).unwrap_or(fg)
        }
        _ => fg,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenColor {
    Comment,
    Keyword,
    String,
    Number,
    Operator,
    Punctuation,
    TypeName,
    PropertyName,
    VariableName,
    Name,
    Foreground,
}

impl TokenColor {
    fn slot(self) -> Option<&'static str> {
        match self {
            Self::Comment => Some("comment"),
            Self::Keyword => Some("keyword"),
            Self::String => Some("string"),
            Self::Number => Some("number"),
            Self::Operator => Some("operator"),
            Self::Punctuation => Some("punctuation"),
            Self::TypeName => Some("typeName"),
            Self::PropertyName => Some("propertyName"),
            Self::VariableName => Some("variableName"),
            Self::Name => Some("name"),
            Self::Foreground => None,
        }
    }
}

const SAMPLE_TOKENS: &[(&str, TokenColor)] = &[
    ("-- ", TokenColor::Comment),
    ("Sample query preview", TokenColor::Comment),
    ("\n", TokenColor::Foreground),
    ("SELECT", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("u", TokenColor::Name),
    (".", TokenColor::Punctuation),
    ("name", TokenColor::PropertyName),
    (",", TokenColor::Punctuation),
    (" ", TokenColor::Foreground),
    ("COUNT", TokenColor::Name),
    ("(", TokenColor::Punctuation),
    ("o", TokenColor::Name),
    (".", TokenColor::Punctuation),
    ("id", TokenColor::PropertyName),
    (")", TokenColor::Punctuation),
    (" ", TokenColor::Foreground),
    ("AS", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("total", TokenColor::Name),
    ("\n", TokenColor::Foreground),
    ("FROM", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("users", TokenColor::Name),
    (" ", TokenColor::Foreground),
    ("u", TokenColor::Name),
    ("\n", TokenColor::Foreground),
    ("WHERE", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("u", TokenColor::Name),
    (".", TokenColor::Punctuation),
    ("status", TokenColor::PropertyName),
    (" ", TokenColor::Foreground),
    ("=", TokenColor::Operator),
    (" ", TokenColor::Foreground),
    ("'active'", TokenColor::String),
    (" ", TokenColor::Foreground),
    ("AND", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("u", TokenColor::Name),
    (".", TokenColor::Punctuation),
    ("age", TokenColor::PropertyName),
    (" ", TokenColor::Foreground),
    (">", TokenColor::Operator),
    (" ", TokenColor::Foreground),
    ("18", TokenColor::Number),
    ("\n", TokenColor::Foreground),
    ("ORDER BY", TokenColor::Keyword),
    (" ", TokenColor::Foreground),
    ("total", TokenColor::Name),
    (" ", TokenColor::Foreground),
    ("DESC", TokenColor::Keyword),
    (";", TokenColor::Punctuation),
];

pub struct SqlSyntaxPreview {
    theme_id: String,
    dark: bool,
}

impl SqlSyntaxPreview {
    pub fn new(theme_id: impl Into<String>, dark: bool) -> Self {
        Self {
            theme_id: theme_id.into(),
            dark,
        }
    }

    pub fn build(&self) -> El {
        let k = kit(self.dark);
        let preset = preset_for(&self.theme_id);
        let palette = preset.palette(self.dark);
        let bg = background_of(palette, self.dark);
        let fg = foreground_of(palette, self.dark);

        let (source, spans) = sample_token_spans(palette, fg);

        let pre = text(source)
            .key("sql-syntax-preview-pre")
            .w_full()
            .px(16.0)
            .py(12.0)
            .font(k.ty.mono.lh(20.4))
            .color(fg)
            .selectable(true)
            .spans(spans)
            .wrap();

        crate::ui::layout::full_column("sql-syntax-preview")
            .mt(8.0)
            .radius(k.radius.lg)
            .clip_rounded(k.radius.lg)
            .border(1.0, k.c.border_base)
            .fill(bg)
            .child(pre)
    }
}

pub fn sample_token_spans(palette: &SqlSyntaxPalette, fg: Color) -> (String, Vec<Span>) {
    let mut source = String::new();
    let mut spans = Vec::with_capacity(SAMPLE_TOKENS.len());
    for &(text, role) in SAMPLE_TOKENS {
        let start = source.len();
        source.push_str(text);
        let end = source.len();
        let color = role.slot().map_or(fg, |slot| slot_of(palette, slot, fg));
        let mut span = Span::new(start, end).color(color);
        if role == TokenColor::Comment {
            span = span.italic();
        }
        spans.push(span);
    }
    (source, spans)
}
