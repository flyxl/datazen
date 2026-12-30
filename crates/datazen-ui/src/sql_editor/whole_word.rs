//! Literal CM6 word edges on the cursor's actual UTF-16 line buffer.
//! The pinned SQL dialect has no extra wordChars. Its cluster edge behavior
//! is based on @marijn/find-cluster-break 1.0.4 (MIT, notice in testdata),
//! not generic UAX #29 and not ECMAScript's \b assertion.
use std::ops::Range;

use super::whole_word_data::{extending_non_mark, NON_EXTENDING_MARKS, OTHER_ALPHABETIC};
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

#[derive(Default)]
struct Properties {
    word: bool,
    extending: bool,
}

/// Both rules use the pinned Unicode 17 categories. Rust's built-in
/// predicates follow the compiler version and can disagree with CodeMirror.
fn properties(code: u32) -> Properties {
    let Some(c) = char::from_u32(code) else {
        // A clipped UTF-16 window can start or end inside a surrogate pair.
        return Properties::default();
    };
    if c.is_ascii() {
        return Properties {
            word: c.is_ascii_alphanumeric() || c == '_',
            extending: false,
        };
    }
    use GeneralCategoryGroup::{Letter, Mark, Number, Symbol};
    let group = c.general_category_group();
    let word = match group {
        Letter | Number => true,
        Mark | Symbol => has(OTHER_ALPHABETIC, code),
        _ => false,
    };
    let extending = if group == Mark {
        !has(NON_EXTENDING_MARKS, code)
    } else {
        extending_non_mark(code)
    };
    Properties { word, extending }
}

const LF: u16 = b'\n' as u16;
const ZWJ: u32 = 0x200d;

fn has(table: &[(u32, u32)], code: u32) -> bool {
    let i = table.partition_point(|&(_, end)| end <= code);
    table.get(i).is_some_and(|&(start, _)| start <= code)
}

fn high(u: u16) -> bool {
    (0xd800..0xdc00).contains(&u)
}
fn low(u: u16) -> bool {
    (0xdc00..0xe000).contains(&u)
}

fn scalar(input: &[u16], at: usize) -> (u32, usize) {
    let first = input[at];
    if let Some(&second) = input.get(at + 1).filter(|&&u| high(first) && low(u)) {
        (
            0x1_0000 + ((u32::from(first) - 0xd800) << 10) + u32::from(second) - 0xdc00,
            2,
        )
    } else {
        (u32::from(first), 1)
    }
}

fn flag(code: u32) -> bool {
    (0x1f1e6..=0x1f1ff).contains(&code)
}

struct ClusterWindow {
    extent: Range<usize>,
    /// Relative, strictly ordered boundaries, including 0 and window end.
    breaks: Vec<usize>,
    words: Vec<Range<usize>>,
}

impl ClusterWindow {
    fn cached<'a>(slot: &'a mut Option<Self>, input: &[u16], extent: Range<usize>) -> &'a Self {
        slot.take_if(|line| line.extent != extent);
        slot.get_or_insert_with(|| Self::build(input, extent))
    }

    fn build(input: &[u16], extent: Range<usize>) -> Self {
        let chunk = &input[extent.clone()];
        let (mut at, mut prior, mut odd_flags) = (0, 0, false);
        let mut breaks = vec![0];
        let mut words = Vec::new();
        while at < chunk.len() {
            let (cp, width) = scalar(chunk, at);
            let info = properties(cp);
            // The pinned algorithm consults the preceding run of flags
            // even when a cursor starts inside it. Any consumed flag is
            // non-ZWJ, so retaining the previous non-ZWJ after pairing
            // has the same effect as advancing it to that flag.
            if at > 0 && prior != ZWJ && cp != ZWJ && !info.extending && !(flag(cp) && odd_flags) {
                breaks.push(at);
            }
            if info.word {
                words.push(at..at + width);
            }
            odd_flags = flag(cp) && (!flag(prior) || !odd_flags);
            prior = cp;
            at += width;
        }
        if at > 0 {
            breaks.push(at);
        }
        Self {
            extent,
            breaks,
            words,
        }
    }

    fn has_word(&self, a: usize, b: usize) -> bool {
        let i = self.words.partition_point(|c| c.start < a);
        self.words.get(i).is_some_and(|c| c.end <= b)
    }

    fn connected(&self, edge: usize) -> bool {
        let middle = self.breaks.partition_point(|&at| at < edge);
        let before = middle.checked_sub(1).map_or(0, |i| self.breaks[i]);
        let after = self
            .breaks
            .get(self.breaks.partition_point(|&at| at <= edge))
            .copied()
            .unwrap_or(edge);
        self.has_word(before, edge) && self.has_word(edge, after)
    }
}

/// CodeMirror EditorState.wordAt uses the entire logical line, rather than
/// the clipped buffer/boundaries used for the Find dock's Whole Word filter.
#[derive(Default)]
pub(super) struct WordAt {
    line: Option<ClusterWindow>,
}

impl WordAt {
    pub(super) fn at(
        &mut self,
        input: &[u16],
        newlines: &[usize],
        at: usize,
        require_start: bool,
    ) -> Option<Range<usize>> {
        if at > input.len() {
            return None;
        }
        let n = newlines.partition_point(|&newline| newline < at);
        let extent = n.checked_sub(1).map_or(0, |i| newlines[i] + 1)
            ..newlines.get(n).copied().unwrap_or(input.len());
        let line = ClusterWindow::cached(&mut self.line, input, extent);
        let pos = at - line.extent.start;
        let (mut from, mut to) = (pos, pos);
        let mut left = line.breaks.partition_point(|&edge| edge < pos);
        while left > 0 && line.has_word(line.breaks[left - 1], from) {
            // Most rejected whole-word hits lie inside a longer identifier.
            // Don't walk its length repeatedly looking for its true start.
            if require_start {
                return None;
            }
            left -= 1;
            from = line.breaks[left];
        }
        let mut right = line.breaks.partition_point(|&edge| edge <= pos);
        while right < line.breaks.len() && line.has_word(to, line.breaks[right]) {
            to = line.breaks[right];
            right += 1;
        }
        (from != to).then(|| from + line.extent.start..to + line.extent.start)
    }
}

#[derive(Default)]
pub(super) struct Filter {
    line: Option<ClusterWindow>,
}

/// A CM Text.iterRange exposes one partial logical line or one literal LF.
/// It only adds up to two units of full-document context for a match spanning
/// StringCursor's current buffer. At a clipped scan edge, the neighbor can
/// legitimately be absent even if it exists in the underlying document.
impl Filter {
    pub(super) fn accepts(
        &mut self,
        input: &[u16],
        newlines: &[usize],
        scan: Range<usize>,
        current: usize,
        matched: Range<usize>,
    ) -> bool {
        let buffer = if input[current] == LF {
            current..current + 1
        } else {
            let n = newlines.partition_point(|&newline| newline < current);
            let start = n.checked_sub(1).map_or(0, |p| newlines[p] + 1);
            let end = newlines.get(n).copied().unwrap_or(input.len());
            start.max(scan.start)..end.min(scan.end)
        };
        let temporary;
        let context = if buffer.start > matched.start || buffer.end < matched.end {
            // CodeMirror's multiline fallback uses document context rather
            // than the clipped cursor, including only two units per side.
            let surround =
                matched.start.saturating_sub(2)..input.len().min(matched.end.saturating_add(2));
            temporary = ClusterWindow::build(input, surround);
            &temporary
        } else {
            ClusterWindow::cached(&mut self.line, input, buffer)
        };
        let lo = matched.start - context.extent.start;
        let hi = matched.end - context.extent.start;
        !context.connected(lo) && !context.connected(hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_word_and_cluster_categories() {
        assert_eq!(unicode_properties::UNICODE_VERSION, (17, 0, 0));
        for (cp, word, extending) in [
            (0x5f, true, false), // underscore
            (0xb2, true, false), // Number, not a decimal digit
            (0x345, true, true), // alphabetic combining mark
            (0x301, false, true),
            (0x558, false, false), // newly alphabetic in Unicode 18
            (0x102b, true, false), // non-extending Myanmar mark
            (0xe33, true, true),   // extending Thai letter
            (0x1f3fb, false, true),
            (0xd800, false, false), // split surrogate
        ] {
            let props = properties(cp);
            assert_eq!(
                (props.word, props.extending),
                (word, extending),
                "U+{cp:04X}"
            );
        }
    }
}
