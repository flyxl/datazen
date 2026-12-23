use datazen_ui_api::SqlSyntaxTheme;
use rune::{Color, Span};

use super::syntax_theme::SyntaxPalette;

use super::model::{is_keyword, KEYWORDS};

pub fn highlight_sql(src: &str, dark: bool) -> Vec<Span> {
    highlight_with_palette(src, SyntaxPalette::live(SqlSyntaxTheme::DEFAULT, dark))
}

pub(crate) fn highlight_with_palette(src: &str, palette: SyntaxPalette) -> Vec<Span> {
    highlight_tokens(src, palette, None)
}

pub(crate) fn highlight_code_block(
    src: &str,
    palette: SyntaxPalette,
    names: (Color, Color),
) -> Vec<Span> {
    highlight_tokens(src, palette, Some(names))
}

fn highlight_tokens(src: &str, palette: SyntaxPalette, names: Option<(Color, Color)>) -> Vec<Span> {
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut spans = Vec::new();
    while i < bytes.len() {
        if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            let start = i;
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            spans.push(Span::new(start, i).color(palette.tokens.comment).italic());
            continue;
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            spans.push(Span::new(start, i).color(palette.tokens.comment).italic());
            continue;
        }
        if bytes[i] == b'\'' || bytes[i] == b'"' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == quote {
                    i += 1;
                    if bytes.get(i) == Some(&quote) {
                        i += 1;
                        continue;
                    }
                    break;
                }
                if bytes[i] == b'\\' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
            let color = if quote == b'"' {
                names.map(|(name, _)| name)
            } else {
                None
            };
            spans.push(Span::new(start, i).color(color.unwrap_or(palette.tokens.string)));
            continue;
        }
        if bytes[i].is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            spans.push(Span::new(start, i).color(palette.tokens.number));
            continue;
        }
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &src[start..i];
            if names.is_some()
                && ["TRUE", "FALSE", "NULL"]
                    .iter()
                    .any(|literal| word.eq_ignore_ascii_case(literal))
            {
                spans.push(Span::new(start, i).color(palette.tokens.number));
            } else if is_keyword(word)
                || (names.is_some()
                    && ["VIEW", "MATERIALIZED", "REPLACE"]
                        .iter()
                        .any(|keyword| word.eq_ignore_ascii_case(keyword)))
            {
                let span = Span::new(start, i).color(palette.tokens.keyword);
                spans.push(if names.is_some() { span } else { span.bold() });
            } else if let Some((name, type_name)) = names {
                let types = [
                    "INTEGER",
                    "INT",
                    "BIGINT",
                    "SMALLINT",
                    "TEXT",
                    "CHAR",
                    "VARCHAR",
                    "REAL",
                    "DOUBLE",
                    "FLOAT",
                    "NUMERIC",
                    "DECIMAL",
                    "BLOB",
                    "BOOLEAN",
                    "DATE",
                    "TIMESTAMP",
                ];
                let color = if types.iter().any(|typ| word.eq_ignore_ascii_case(typ)) {
                    type_name
                } else {
                    name
                };
                spans.push(Span::new(start, i).color(color));
            }
            continue;
        }
        let color = match bytes[i] {
            b'=' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'!' | b'|' | b'&' => {
                palette.operator
            }
            b'.' | b',' | b';' | b'(' | b')' | b'[' | b']' => palette.punctuation,
            _ => None,
        };
        if let Some(color) = color {
            spans.push(Span::new(i, i + 1).color(color));
        }
        i += 1;
    }
    spans
}

// keep KEYWORDS referenced to avoid unused warning pattern in some builds? not needed.
#[allow(dead_code)]
fn _keywords_len() -> usize {
    KEYWORDS.len()
}
