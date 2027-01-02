
use rune::{Color, Span};

use crate::ui::palette::yaml_palette;

fn is_atom_literal(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~"
    )
}

fn is_number_literal(word: &str) -> bool {
    let rest = word.strip_prefix(['+', '-']).unwrap_or(word);
    let mut mantissa_end = 0usize;
    let bytes = rest.as_bytes();
    while mantissa_end < bytes.len() && bytes[mantissa_end].is_ascii_digit() {
        mantissa_end += 1;
    }
    if mantissa_end == 0 {
        return false;
    }
    let mut at = mantissa_end;
    if at < bytes.len() && bytes[at] == b'.' {
        at += 1;
        let mut frac = 0usize;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
            frac += 1;
        }
        if frac == 0 {
            return false;
        }
    }
    if at < bytes.len() && (bytes[at] == b'e' || bytes[at] == b'E') {
        at += 1;
        if at < bytes.len() && (bytes[at] == b'+' || bytes[at] == b'-') {
            at += 1;
        }
        let mut exponent = 0usize;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
            exponent += 1;
        }
        if exponent == 0 {
            return false;
        }
    }
    at == bytes.len()
}

#[inline]
fn is_plain_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'/' | b'-')
}

pub fn highlight_yaml(src: &str, foreground: Color, dark: bool) -> Vec<Span> {
    let palette = yaml_palette(dark, foreground);
    let mut spans = Vec::new();
    let mut line_start = 0usize;
    for line in src.split('\n') {
        let mut in_value = false;
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b' ' || bytes[i] == b'\t' {
                i += 1;
                continue;
            }
            let ch = bytes[i];
            if ch == b'#' {
                spans.push(
                    Span::new(line_start + i, line_start + line.len())
                        .color(palette.comment)
                        .italic(),
                );
                i = line.len();
                continue;
            }
            if ch == b'|' || ch == b'>' {
                spans
                    .push(Span::new(line_start + i, line_start + i + 1).color(palette.punctuation));
                in_value = true;
                i += 1;
                continue;
            }
            if matches!(ch, b'[' | b']' | b'{' | b'}' | b',' | b'-') {
                spans
                    .push(Span::new(line_start + i, line_start + i + 1).color(palette.punctuation));
                in_value = false;
                i += 1;
                continue;
            }
            if ch == b'&' || ch == b'*' {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
                {
                    i += 1;
                }
                spans
                    .push(Span::new(line_start + start, line_start + i).color(palette.punctuation));
                continue;
            }
            if ch == b'"' || ch == b'\'' {
                let quote = ch;
                let start = i;
                i += 1;
                while i < bytes.len() {
                    let c = bytes[i];
                    i += 1;
                    if c == quote {
                        break;
                    }
                    if quote == b'"' && c == b'\\' && i < bytes.len() {
                        i += 1;
                    }
                }
                if i < bytes.len() && bytes[i] == b':' {
                    i += 1;
                    in_value = true;
                    spans
                        .push(Span::new(line_start + start, line_start + i).color(palette.keyword));
                } else {
                    spans.push(Span::new(line_start + start, line_start + i).color(palette.string));
                }
                continue;
            }
            if ch == b'$' {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    let c = bytes[i];
                    i += 1;
                    if c == b'}' {
                        break;
                    }
                }
                spans
                    .push(Span::new(line_start + start, line_start + i).color(palette.punctuation));
                continue;
            }
            if is_plain_word(ch) {
                let start = i;
                while i < bytes.len() && is_plain_word(bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b':' {
                    i += 1;
                    in_value = true;
                    spans
                        .push(Span::new(line_start + start, line_start + i).color(palette.keyword));
                    continue;
                }
                while i < bytes.len() && bytes[i] != b'#' {
                    i += 1;
                }
                let text = line[start..i].trim();
                if text.is_empty() {
                    continue;
                }
                let tag_color = if is_atom_literal(text) {
                    palette.atom
                } else if is_number_literal(text) {
                    palette.number
                } else if in_value {
                    palette.string
                } else {
                    palette.foreground
                };
                spans.push(Span::new(line_start + start, line_start + i).color(tag_color));
                continue;
            }
            i += 1;
            in_value = false;
        }
        line_start += line.len() + 1;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors(src: &str) -> Vec<(usize, usize, rune::Color)> {
        let dark = true;
        let foreground = rune::Color::WHITE;
        highlight_yaml(src, foreground, dark)
            .into_iter()
            .map(|s| {
                (
                    s.start as usize,
                    s.end as usize,
                    s.color.unwrap_or(foreground),
                )
            })
            .collect()
    }

    #[test]
    fn comments_keys_values_and_flow_punctuation_route_to_their_tags() {
        let src = "name: audit\nsteps:\n  - compare structures\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 0 && *to == 5 && *c == palette.keyword),
            "the mapping key plus its colon is keyword-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 6 && *to == 11 && *c == palette.string),
            "the trailing scalar after a key is string-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 12 && *to == 18 && *c == palette.keyword),
            "the second key is keyword-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 21 && *to == 22 && *c == palette.punctuation),
            "the list marker is punctuation-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 23 && *to == 41 && *c == palette.foreground),
            "a bare scalar after a list marker is foreground-colored: {spans:?}"
        );
    }

    #[test]
    fn comment_lines_atom_and_number_scalars_route_to_their_tags() {
        let src = "# hint\nenabled: true\ncount: 42\nratio: +3.5e-1\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 0 && *to == 6 && *c == palette.comment),
            "the comment is comment-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 16 && *to == 20 && *c == palette.atom),
            "the true atom literal is atom-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 28 && *to == 30 && *c == palette.number),
            "the number scalar is number-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 39 && *to == 45 && *c == palette.number),
            "the signed exponent literal is number-colored (the sign byte rides no span — React's null token): {spans:?}"
        );
    }

    #[test]
    fn param_interpolation_and_anchors_route_to_the_punctuation_tag() {
        let src = "sql: ${id}\nanchor: &base\nto: *base\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 5 && *to == 10 && *c == palette.punctuation),
            "the ${{id}} interpolation (closer included) is punctuation-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 19 && *to == 24 && *c == palette.punctuation),
            "the &base anchor name rides with its marker: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 29 && *to == 34 && *c == palette.punctuation),
            "the *base alias rides with its marker: {spans:?}"
        );
    }

    #[test]
    fn a_mid_scalar_param_ref_is_swallowed_by_the_greedy_scalar() {
        let src = "sql: SELECT ${id} FROM t\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 5 && *to == 24 && *c == palette.string),
            "the whole trailing SQL scalar (the ${{id}} included) is one string-colored span: {spans:?}"
        );
        assert!(
            !spans.iter().any(|(_, _, c)| *c == palette.punctuation),
            "no punctuation-tagged span survives mid-scalar: {spans:?}"
        );
    }

    #[test]
    fn quoted_strings_keys_and_block_scalars_route_to_their_tags() {
        let src = "label: \"plain quoted\"\n'quoted key': v\nlong: |\n  literal block\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 7 && *to == 21 && *c == palette.string),
            "the double-quoted string is string-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 22 && *to == 35 && *c == palette.keyword),
            "the quoted key plus its colon is keyword-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 44 && *to == 45 && *c == palette.punctuation),
            "the block-scalar introducer is punctuation-colored: {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 48 && *to == 61 && *c == palette.foreground),
            "the literal block's body is foreground-colored (the per-line reset): {spans:?}"
        );
    }

    #[test]
    fn inline_comment_truncates_a_trailing_scalar() {
        let src = "mode: draft # open note\n";
        let palette = yaml_palette(true, rune::Color::WHITE);
        let spans = colors(src);
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 6 && *to == 12 && *c == palette.string),
            "the value scalar stops before the '#' (its trailing space rides the span; trim only classifies): {spans:?}"
        );
        assert!(
            spans
                .iter()
                .any(|(from, to, c)| *from == 12 && *to == 23 && *c == palette.comment),
            "the inline comment is comment-colored: {spans:?}"
        );
    }
}
