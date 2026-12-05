// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from DataZen's GPL-3.0-or-later extension-points package, pinned
// 5fc019e2962b4750e5dd62fa1b7162ca0e50a8df:
// packages/extension-points/src/sql-editor/{scanner,tokens}.ts.
// Private boundary-mode port only. No SQL validity/execution guarantee.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Semicolon, LineComment, BlockComment, SingleQuoted, DoubleQuoted, BacktickQuoted,
    BracketQuoted, DollarQuoted, OpenParen, CloseParen, Other,
}
impl Kind {
    fn is_comment(self) -> bool { matches!(self, Self::LineComment | Self::BlockComment) }

}

#[derive(PartialEq, Eq, Debug)]
struct Token(Kind, usize, usize, usize); // kind, UTF-16 from, to, depth before token
fn ws(c: u16) -> bool { matches!(c, 32 | 9 | 10 | 13 | 12) }
fn ident(c: u16) -> bool { matches!(c, 65..=90 | 97..=122 | 48..=57 | 95) }
fn tag(source: &[u16], start: usize) -> Option<&[u16]> {
    if source.get(start) != Some(&36) { return None; }
    let mut end = start + 1;
    while source.get(end).is_some_and(|&c| ident(c)) { end += 1; }
    (source.get(end) == Some(&36)).then(|| &source[start..end + 1])
}
fn other_break(c: u16, next: u16) -> bool {
    (c == 45 && next == 45) || (c == 47 && next == 42)
        || matches!(c, 35 | 39 | 34 | 96 | 91 | 59 | 40 | 41 | 44) || ws(c)
}
fn scan_boundary(s: &[u16]) -> (Vec<Token>, usize) {
    let mut out = Vec::new();
    let (mut i, mut depth) = (0usize, 0usize);
    while i < s.len() {
        let start = i;
        let c = s[i];
        let next = s.get(i+1).copied().unwrap_or(0);
        let kind = match c {
            c if ws(c) => {
                i += 1;
                while i < s.len() && ws(s[i]) { i += 1; }
                continue;
            }
            35 | 45 if c == 35 || next == 45 => {
                i += if c == 35 { 1 } else { 2 };
                while i < s.len() && s[i] != 10 { i += 1; }
                Kind::LineComment
            }
            47 if next == 42 => {
                i += 2;
                while i + 1 < s.len() && (s[i], s[i+1]) != (42, 47) { i += 1; }
                if i + 1 < s.len() { i += 2; }
                // Pinned JS consumes only through its loop for unterminated comments.
                Kind::BlockComment
            }
            39 | 34 | 96 | 91 => {
                let close = if c == 91 { 93 } else { c };
                i += 1;
                while i < s.len() {
                    if s[i] == close {
                        if c != 96 && s.get(i+1) == Some(&close) { i += 2; continue; }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                match c { 39 => Kind::SingleQuoted, 34 => Kind::DoubleQuoted,
                          96 => Kind::BacktickQuoted, _ => Kind::BracketQuoted }
            }
            59 | 40 | 41 | 44 => {
                i += 1;
                match c {59 => Kind::Semicolon, 40 => Kind::OpenParen,
                         41 => Kind::CloseParen, _ => Kind::Other}
            }
            _ => {
                if let Some(open) = tag(s, i) {
                    if let Some(close) = (i + open.len()..s.len()).find(|&j| tag(s, j) == Some(open)) {
                        i = close + open.len();
                        out.push(Token(Kind::DollarQuoted, start, i, depth));
                        continue;
                    }
                }
                while i < s.len() && !other_break(s[i], s.get(i+1).copied().unwrap_or(0)) { i += 1; }
                debug_assert!(i > start);
                continue;
            }
        };
        out.push(Token(kind, start, i, depth));
        match kind { Kind::OpenParen => depth += 1, Kind::CloseParen => depth = depth.saturating_sub(1), _ => () }
    }
    (out, depth)
}
