//! Rune port of `packages/frontend/src/components/SqlSyntaxPreview.tsx`
//! (136 lines, T241): the Settings page's static SQL syntax preview —
//! the sample query painted with the selected preset's colours, no
//! editor instance needed.
//!
//! The editor and both preview surfaces share the built-in syntax palettes.
//!
//! ## Token tagging
//!
//! `SAMPLE_TOKENS` mirrors the CodeMirror SQL parser's tagging, exactly
//! as the React table does: dotted member access (`u.name`) is
//! `name` + `propertyName`, bare identifiers and built-in functions
//! (`COUNT`) are `name`, the clauses are `keyword`, and the literals
//! / operators / punctuation are as expected.
//!
//! ## Rendering
//!
//! React's per-token `<span>`s become one `text` element with one
//! `Span` per token (the `Span` API is the rune text model's coloured
//! slice); the comment tokens carry the italic flag (`fontStyle:
//! italic`). The `<pre overflow-x-auto>` is unwrapped mono text (the
//! `ai_code_block` SQL arm's mapping) inside the rounded, clipped
//! `overflow-hidden` root; `select-text` is `El::selectable(true)`.
//!
//! ## Key convention
//!
//! React gives none of these a `data-testid`, so the keys are new and
//! documented here for the settings wiring task that mounts the preview:
//!
//! | part | key |
//! |---|---|
//! | root | `sql-syntax-preview` |
//! | pre | `sql-syntax-preview-pre` |
//!
//! The live Settings picker shares this token map, with its own horizontally
//! scrolling layout and the runtime palette from datazen-ui-api.

use rune::{text, Color, El, Span};

use crate::ui::kit::kit;
pub use datazen_ui_api::{Palette as SqlSyntaxPalette, SqlSyntaxPreset, SQL_SYNTAX_PRESETS};

pub fn preset_for(id: &str) -> &'static SqlSyntaxPreset {
    SqlSyntaxPreset::resolve(id)
}

/// React's background fallback: `palette.background ?? (dark ?
/// '#1e1e1e' : '#ffffff')`.
pub fn background_of(palette: &SqlSyntaxPalette, dark: bool) -> Color {
    palette
        .get("background")
        .and_then(rune::color::hex)
        .or_else(|| rune::color::hex(if dark { "#1e1e1e" } else { "#ffffff" }))
        .unwrap_or(Color::WHITE)
}

/// React's foreground fallback: `palette.foreground ?? (dark ?
/// '#d4d4d4' : '#000000')`.
pub fn foreground_of(palette: &SqlSyntaxPalette, dark: bool) -> Color {
    palette
        .get("foreground")
        .and_then(rune::color::hex)
        .or_else(|| rune::color::hex(if dark { "#d4d4d4" } else { "#000000" }))
        .unwrap_or(Color::BLACK)
}

/// One resolved slot colour: the preset's hex, or the foreground when
/// the slot is absent (React's `palette[key] ?? fg`).
pub fn slot_of(palette: &SqlSyntaxPalette, slot: &str, fg: Color) -> Color {
    match slot {
        "keyword" | "string" | "number" | "comment" | "operator" | "punctuation" | "typeName"
        | "propertyName" | "variableName" | "name" => {
            palette.get(slot).and_then(rune::color::hex).unwrap_or(fg)
        }
        _ => fg,
    }
}

/// React `TokenDef.colorKey`: the six contract keys plus the four
/// extended slots and the foreground fallback.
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
    /// The palette slot the key reads, or `None` for `foreground`.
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

// Preserve CodeMirror's token boundaries, including comments and whitespace.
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

/// The preview: the sample query painted with the preset's colours.
/// Build it with the selected `themeId` and the surface's dark flag.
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

    /// The painted sample. React's root: `mt-2 overflow-hidden
    /// rounded-lg border border-edge text-[12px] leading-[1.7]` over
    /// the preset background, the `<pre>` unwrapped mono text with one
    /// coloured span per token.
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
            // React: `px-4 py-3 font-mono select-text`, `margin: 0`.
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

/// The sample's one-text form: the tokens concatenated in order, each
/// with its coloured span (the comment tokens italic). This is React's
/// per-token `<span>` list as the text model's span list — one span
/// per token, covering the text with no gaps or overlaps.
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
