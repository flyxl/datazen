//! CodeMirror's Delete Line command for the focused Query draft. Work in the
//! existing Native logical-line/UTF-8 model; never normalize draft bytes.
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::{
    model::{Sel, Selection, SqlEditor},
    navigation::{following_line, grapheme_edge, line_bounds},
};

fn selected_line_groups(doc: &str, ranges: &[Sel]) -> Vec<Range<usize>> {
    let mut ranges = ranges.to_vec();
    ranges.sort_by_key(|sel| sel.from());
    let mut groups: Vec<Range<usize>> = Vec::new();
    for sel in ranges {
        let first = line_bounds(doc, sel.from());
        let mut last = line_bounds(doc, sel.to());
        if sel.from() < sel.to() && last.start == sel.to() {
            // A selection ending at the next line's start doesn't touch it.
            last = line_bounds(doc, last.start - 1);
        }
        if let Some(group) = groups.last_mut().filter(|group| {
            first.start <= group.end
                || following_line(doc, group, true).is_some_and(|line| first.start == line.start)
        }) {
            group.end = group.end.max(last.end);
        } else {
            groups.push(first.start..last.end);
        }
    }
    groups
}

fn line_cuts(doc: &str, ranges: &[Sel]) -> Vec<Range<usize>> {
    selected_line_groups(doc, ranges)
        .into_iter()
        .filter_map(|lines| {
            let mut cut = lines.clone();
            if lines.start > 0 {
                // The logical separator is one LF or an entire CRLF.
                let lf = lines.start - 1;
                cut.start = if lf > 0 && doc.as_bytes()[lf - 1] == b'\r' {
                    lf - 1
                } else {
                    lf
                };
            } else if let Some(next) = following_line(doc, &lines, true) {
                cut.end = next.start;
            }
            (!cut.is_empty()).then_some(cut)
        })
        .collect()
}

fn map_after_cuts(at: usize, cuts: &[Range<usize>]) -> usize {
    let mut removed = 0;
    for cut in cuts {
        if at < cut.start {
            break;
        }
        if at <= cut.end {
            return cut.start - removed;
        }
        removed += cut.end - cut.start;
    }
    at - removed
}

impl SqlEditor {
    pub(crate) fn delete_query_lines(&mut self) -> bool {
        if self.composition().is_some() {
            return false;
        }
        let doc = &self.document.text;
        let cuts = line_cuts(doc, self.selection.ranges());
        if cuts.is_empty() {
            return false;
        }
        // CodeMirror plans one vertical movement per original selection,
        // then maps those caret destinations through the complete deletion.
        let mut carets: Vec<(usize, bool)> = self
            .selection
            .ranges()
            .iter()
            .enumerate()
            .map(|(i, sel)| {
                let head = grapheme_edge(doc, sel.head, false);
                let line = line_bounds(doc, head);
                let column = self
                    .preferred_columns
                    .get(i)
                    .copied()
                    .unwrap_or_else(|| doc[line.start..head].graphemes(true).count());
                let down = following_line(doc, &line, true).map_or(doc.len(), |next| {
                    doc[next.clone()]
                        .grapheme_indices(true)
                        .nth(column)
                        .map_or(next.end, |(offset, _)| next.start + offset)
                });
                (
                    map_after_cuts(down, &cuts),
                    i == self.selection.main_index(),
                )
            })
            .collect();
        carets.sort_by_key(|(byte, _)| *byte);
        let mut unique: Vec<(usize, bool)> = Vec::with_capacity(carets.len());
        for (byte, main) in carets {
            if let Some(previous) = unique.last_mut().filter(|p| p.0 == byte) {
                previous.1 |= main;
            } else {
                unique.push((byte, main));
            }
        }
        let main = unique.iter().position(|(_, main)| *main).unwrap_or(0);
        self.push_history();
        for cut in cuts.into_iter().rev() {
            self.splice_doc(cut.start, cut.end, "");
        }
        self.selection = Selection {
            ranges: unique
                .into_iter()
                .map(|(byte, _)| Sel::caret(byte))
                .collect(),
            main,
        };
        self.preferred_columns.clear();
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
        true
    }
}
