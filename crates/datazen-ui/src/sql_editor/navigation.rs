//! User movement operates on Unicode graphemes; the rest of the editor keeps
//! UTF-8 byte ranges (SQL selection/execution and completion use exact ranges).
use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use super::model::{boundary, Sel, Selection, SqlEditor};

#[derive(Clone, Copy)]
pub(super) enum Motion {
    Grapheme(bool),
    Word(bool),
    LineEdge(bool),
    SmartLineStart,
    DocumentEdge(bool),
    Vertical(bool),
}

fn step(doc: &str, at: usize, forward: bool) -> usize {
    let at = boundary(doc, at);
    let mut cursor = GraphemeCursor::new(at, doc.len(), true);
    let next = if forward {
        cursor.next_boundary(doc, 0)
    } else {
        cursor.prev_boundary(doc, 0)
    };
    next.ok()
        .flatten()
        .unwrap_or(if forward { doc.len() } else { 0 })
}

pub(super) fn grapheme_edge(doc: &str, at: usize, forward: bool) -> usize {
    let at = boundary(doc, at);
    let mut cursor = GraphemeCursor::new(at, doc.len(), true);
    if matches!(cursor.is_boundary(doc, 0), Ok(true)) {
        at
    } else {
        step(doc, at, forward)
    }
}

pub(super) fn edit_range(doc: &str, sel: Sel) -> (usize, usize) {
    let from = grapheme_edge(doc, sel.from(), false);
    let to = if sel.from() == sel.to() {
        from
    } else {
        grapheme_edge(doc, sel.to(), true)
    };
    (from, to)
}

/// Lines expose contents but not their LF/CRLF terminators. At a line break
/// the caret is still on the preceding line until it crosses the grapheme.
pub(super) fn line_bounds(doc: &str, at: usize) -> Range<usize> {
    let at = boundary(doc, at);
    let start = doc[..at].rfind('\n').map_or(0, |i| i + 1);
    let next = doc[at..].find('\n').map(|i| at + i);
    let end = next.map_or(doc.len(), |i| {
        if i > start && doc.as_bytes()[i - 1] == b'\r' {
            i - 1
        } else {
            i
        }
    });
    start..end
}

pub(super) fn following_line(doc: &str, line: &Range<usize>, down: bool) -> Option<Range<usize>> {
    if down {
        doc[line.end..]
            .find('\n')
            .map(|i| line_bounds(doc, line.end + i + 1))
    } else {
        line.start.checked_sub(1).map(|i| line_bounds(doc, i))
    }
}

fn word_edge(doc: &str, at: usize, forward: bool) -> usize {
    let is_word = |s: &str| s.chars().any(|c| c.is_alphanumeric() || c == '_');
    let words = doc.split_word_bound_indices().filter(|(_, s)| is_word(s));
    if forward {
        words
            .map(|(i, s)| i + s.len())
            .find(|&end| end > at)
            .unwrap_or(doc.len())
    } else {
        words
            .map(|(i, _)| i)
            .take_while(|&start| start < at)
            .last()
            .unwrap_or(0)
    }
}

struct RangeGoal {
    sel: Sel,
    main: bool,
    column: usize,
}

/// Navigation can merge two ranges (e.g. two carets on short lines). Keep
/// the main identity and its direction; never leave duplicate edit ranges.
fn merge(mut ranges: Vec<RangeGoal>) -> (Selection, Vec<usize>) {
    ranges.sort_by_key(|range| (range.sel.from(), range.sel.to()));
    let mut merged: Vec<RangeGoal> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged
            .last_mut()
            .filter(|last| last.sel.to() >= range.sel.from())
        {
            let from = last.sel.from();
            let to = last.sel.to().max(range.sel.to());
            let source = if range.main { &range } else { &*last };
            let reversed = source.sel.anchor > source.sel.head;
            last.column = source.column;
            last.main |= range.main;
            last.sel = if reversed {
                Sel {
                    anchor: to,
                    head: from,
                }
            } else {
                Sel {
                    anchor: from,
                    head: to,
                }
            };
        } else {
            merged.push(range);
        }
    }
    let main = merged.iter().position(|range| range.main).unwrap_or(0);
    let (ranges, columns) = merged
        .into_iter()
        .map(|range| (range.sel, range.column))
        .unzip();
    (Selection { ranges, main }, columns)
}

impl SqlEditor {
    pub(super) fn move_caret(&mut self, motion: Motion, extend: bool) {
        self.completion_close();
        let doc = &self.document.text;
        let vertical = matches!(motion, Motion::Vertical(_));
        let previous = std::mem::take(&mut self.preferred_columns);
        let ranges = self
            .selection
            .ranges()
            .iter()
            .enumerate()
            .map(|(i, sel)| {
                let mut column = 0;
                let head = grapheme_edge(doc, sel.head, false);
                let to = match motion {
                    Motion::Grapheme(right) | Motion::Word(right)
                        if !extend && sel.from() != sel.to() =>
                    {
                        grapheme_edge(doc, if right { sel.to() } else { sel.from() }, right)
                    }
                    Motion::Grapheme(right) => step(doc, sel.head, right),
                    Motion::Word(right) => grapheme_edge(doc, word_edge(doc, head, right), right),
                    Motion::LineEdge(end) => {
                        let line = line_bounds(doc, head);
                        if end {
                            line.end
                        } else {
                            line.start
                        }
                    }
                    Motion::SmartLineStart => {
                        let line = line_bounds(doc, head);
                        // CodeMirror inspects at most 100 UTF-16 units. Every
                        // JS whitespace character is one UTF-16 unit, and the
                        // first non-whitespace ends the scan.
                        let spaces: usize = doc[line.clone()]
                            .chars()
                            .take(100)
                            .take_while(|ch| super::line_comment::indent_char(*ch))
                            .map(char::len_utf8)
                            .sum();
                        let indent = grapheme_edge(doc, line.start + spaces, false);
                        if head == indent {
                            line.start
                        } else {
                            indent
                        }
                    }
                    Motion::DocumentEdge(end) => {
                        if end {
                            doc.len()
                        } else {
                            0
                        }
                    }
                    Motion::Vertical(down) => {
                        let line = line_bounds(doc, head);
                        column = previous
                            .get(i)
                            .copied()
                            .unwrap_or_else(|| doc[line.start..head].graphemes(true).count());
                        following_line(doc, &line, down).map_or(
                            if down { doc.len() } else { 0 },
                            |next| {
                                doc[next.clone()]
                                    .grapheme_indices(true)
                                    .nth(column)
                                    .map_or(next.end, |(offset, _)| next.start + offset)
                            },
                        )
                    }
                };
                let anchor = if extend {
                    grapheme_edge(doc, sel.anchor, sel.anchor > sel.head)
                } else {
                    to
                };
                RangeGoal {
                    sel: Sel { anchor, head: to },
                    main: i == self.selection.main_index(),
                    column,
                }
            })
            .collect();
        let (selection, columns) = merge(ranges);
        self.selection = selection;
        self.keep_bracket_closers_on_main_line();
        if vertical {
            self.preferred_columns = columns;
        }
    }

    /// CodeMirror's selectLine: expand to complete logical lines, including
    /// their available terminators, without editing the document or history.
    pub(crate) fn select_query_lines(&mut self) {
        if self.composition().is_some() {
            return;
        }
        let doc = &self.document.text;
        // Native adds carets in gesture order; CodeMirror's source ranges
        // are already document-ordered before adjacent lines are joined.
        let mut source = self.selection.ranges().to_vec();
        source.sort_unstable_by_key(|range| (range.from(), range.to()));
        let mut ranges: Vec<Sel> = Vec::with_capacity(source.len());
        for selection in source {
            let from = line_bounds(doc, selection.from()).start;
            let mut last = line_bounds(doc, selection.to());
            if selection.from() < selection.to() && last.start == selection.to() {
                // A range ending at the next line's start does not touch it.
                last = line_bounds(doc, last.start - 1);
            }
            let to = following_line(doc, &last, true).map_or(doc.len(), |next| next.start);
            if let Some(previous) = ranges.last_mut().filter(|previous| previous.head >= from) {
                previous.head = previous.head.max(to);
            } else {
                ranges.push(Sel {
                    anchor: from,
                    head: to,
                });
            }
        }
        // Like CodeMirror, output ranges are forward and the first is main.
        self.selection = Selection { ranges, main: 0 };
        self.preferred_columns.clear();
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
    }

    /// Add a caret on each neighboring logical line while preserving existing
    /// selections. Reuse the Native grapheme column for the horizontal goal.
    pub(crate) fn add_query_vertical_carets(&mut self, down: bool) -> bool {
        if self.composition().is_some() {
            return false;
        }
        let doc = &self.document.text;
        let column_at = |position| {
            let head = grapheme_edge(doc, position, false);
            let line = line_bounds(doc, head);
            doc[line.start..head].graphemes(true).count()
        };
        let mut targets: Vec<(Sel, usize)> = self
            .selection
            .ranges()
            .iter()
            .copied()
            .enumerate()
            .map(|(i, sel)| {
                let column = self
                    .preferred_columns
                    .get(i)
                    .copied()
                    .unwrap_or_else(|| column_at(sel.head));
                (sel, column)
            })
            .collect();
        // Native pointer insertion can store ranges in gesture order.
        targets.sort_by_key(|(range, _)| range.from());
        let mut new_main = None;
        for i in 0..targets.len() {
            let (range, column) = targets[i];
            let head = grapheme_edge(doc, range.head, false);
            let Some(neighbor) = following_line(doc, &line_bounds(doc, head), down) else {
                continue;
            };
            let at = doc[neighbor.clone()]
                .grapheme_indices(true)
                .nth(column)
                .map_or(neighbor.end, |(offset, _)| neighbor.start + offset);
            // CodeMirror deduplicates heads before normalizing overlaps.
            if targets.iter().any(|(existing, _)| existing.head == at) {
                continue;
            }
            targets.push((Sel::caret(at), column));
            new_main = Some(at);
        }
        let Some(head) = new_main else { return false };
        // Stable order matters when a new caret has the same start as an
        // existing range. Normalize like EditorSelection.create: a later
        // empty range can touch and join, a nonempty range must overlap.
        targets.sort_by_key(|(range, _)| range.from());
        let mut normalized: Vec<(Sel, usize, bool)> = Vec::with_capacity(targets.len());
        for (next, column) in targets {
            let main = next.head == head;
            if let Some((last, goal, was_main)) = normalized.last_mut().filter(|(last, _, _)| {
                next.from() < last.to() || (next.anchor == next.head && next.from() == last.to())
            }) {
                let from = last.from();
                let to = last.to().max(next.to());
                *last = if next.anchor > next.head {
                    Sel {
                        anchor: to,
                        head: from,
                    }
                } else {
                    Sel {
                        anchor: from,
                        head: to,
                    }
                };
                *goal = column_at(last.head);
                *was_main |= main;
            } else {
                normalized.push((next, column, main));
            }
        }
        let main = normalized
            .iter()
            .position(|(_, _, main)| *main)
            .expect("the newly added caret belongs to a normalized range");
        let (ranges, columns) = normalized
            .into_iter()
            .map(|(range, column, _)| (range, column))
            .unzip();
        self.selection = Selection { ranges, main };
        self.preferred_columns = columns;
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
        true
    }

    pub(super) fn delete_grapheme(&mut self, forward: bool) {
        if self.composition().is_some() {
            return;
        }
        let doc = &self.document.text;
        let ranges: Vec<_> = self
            .selection
            .ranges()
            .iter()
            .enumerate()
            .map(|(i, sel)| {
                let (from, to) = if sel.from() != sel.to() {
                    edit_range(doc, *sel)
                } else if forward {
                    (
                        grapheme_edge(doc, sel.head, false),
                        step(doc, sel.head, true),
                    )
                } else {
                    (
                        step(doc, sel.head, false),
                        grapheme_edge(doc, sel.head, true),
                    )
                };
                RangeGoal {
                    sel: Sel {
                        anchor: from,
                        head: to,
                    },
                    main: i == self.selection.main_index(),
                    column: 0,
                }
            })
            .collect();
        if ranges
            .iter()
            .all(|range| range.sel.anchor == range.sel.head)
        {
            return;
        }
        self.push_history();
        self.selection = merge(ranges).0;
        self.change_by_range(|sel| (sel.from(), sel.to(), String::new()));
    }
}
