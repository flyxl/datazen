use super::{model::boundary, Sel, Selection, SqlEditor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BracketCloser {
    id: u64,
    byte: usize,
    closer: u8,
}

#[derive(Debug, Default)]
pub(super) struct BracketClosers {
    next_id: u64,
    marks: Vec<BracketCloser>,
}

impl BracketClosers {
    fn add(&mut self, byte: usize, closer: u8) {
        self.next_id = self.next_id.wrapping_add(1);
        self.marks.push(BracketCloser {
            id: self.next_id,
            byte,
            closer,
        });
    }

    pub(super) fn snapshot(&self) -> Vec<BracketCloser> {
        self.marks.clone()
    }

    pub(super) fn restore_survivors(&mut self, mut before: Vec<BracketCloser>) {
        before.retain(|old| self.marks.iter().any(|now| now.id == old.id));
        self.marks = before;
    }

    pub(super) fn map_edit(&mut self, from: usize, to: usize, inserted: usize) {
        self.marks.retain_mut(|mark| {
            if (from..to).contains(&mark.byte) {
                return false;
            }
            if mark.byte >= to {
                mark.byte = mark.byte - (to - from) + inserted;
            }
            true
        });
    }

    pub(super) fn map_batch(&mut self, mut map: impl FnMut(usize) -> Option<usize>) {
        self.marks.retain_mut(|mark| match map(mark.byte) {
            Some(at) => {
                mark.byte = at;
                true
            }
            None => false,
        });
    }

    fn contains(&self, byte: usize, closer: u8) -> bool {
        self.marks
            .iter()
            .any(|mark| mark.byte == byte && mark.closer == closer)
    }
}

fn can_pair_here(doc: &str, at: usize) -> bool {
    doc[at..].chars().next().is_none_or(|ch| {
        matches!(ch, ')' | ']' | '}' | ':' | ';' | '>'
            | '\u{9}'..='\u{d}' | ' ' | '\u{a0}' | '\u{1680}'
            | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}'
            | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

impl SqlEditor {
    pub(super) fn keep_bracket_closers_on_main_line(&mut self) {
        if self.bracket_closers.marks.is_empty() {
            return;
        }
        let at = boundary(&self.document.text, self.selection.main().head);
        let from = self.document.text[..at]
            .rfind(['\r', '\n'])
            .map_or(0, |br| br + 1);
        let to = self.document.text[at..]
            .find(['\r', '\n'])
            .map_or(self.document.text.len(), |br| at + br);
        self.bracket_closers.marks.retain(|mark| {
            (from..to).contains(&mark.byte)
                && self.document.text.as_bytes().get(mark.byte) == Some(&mark.closer)
        });
    }

    pub(crate) fn type_query_bracket(&mut self, key: &str) -> bool {
        if self.composition().is_some() {
            return false;
        }
        let (open, close, pair) = match key {
            "(" => ("(", ")", "()"),
            "[" => ("[", "]", "[]"),
            "{" => ("{", "}", "{}"),
            ")" => return self.step_over_bracket_closers(b')'),
            "]" => return self.step_over_bracket_closers(b']'),
            "}" => return self.step_over_bracket_closers(b'}'),
            _ => return false,
        };
        self.open_bracket_pair(open, close, pair)
    }

    fn open_bracket_pair(&mut self, open: &str, close: &str, pair: &str) -> bool {
        let main = self.selection.main_index();
        let mut ranges = self
            .selection
            .ranges()
            .iter()
            .copied()
            .enumerate()
            .collect::<Vec<_>>();
        ranges.sort_by_key(|(_, range)| (range.from(), range.to()));
        if ranges.is_empty()
            || ranges.iter().any(|(_, range)| {
                range.to() > self.document.text.len()
                    || !self.document.text.is_char_boundary(range.from())
                    || !self.document.text.is_char_boundary(range.to())
                    || (range.from() == range.to()
                        && !can_pair_here(&self.document.text, range.from()))
            })
            || ranges.windows(2).any(|pair| {
                let (left, right) = (pair[0].1, pair[1].1);
                left.to() > right.from() || (left.from() == right.from() && left.to() == right.to())
            })
        {
            return false;
        }

        let mut selected = self.selection.clone();
        let mut fresh_closers = Vec::with_capacity(ranges.len());
        for (order, (index, range)) in ranges.iter().copied().enumerate() {
            let shift = 2 * order + 1;
            selected.ranges[index] = Sel {
                anchor: range.anchor + shift,
                head: range.head + shift,
            };
            fresh_closers.push(range.to() + shift);
        }
        selected.main = main;
        self.push_history();
        for (_, range) in ranges.into_iter().rev() {
            let (from, to) = (range.from(), range.to());
            if from == to {
                self.splice_doc(from, to, pair);
            } else {
                self.splice_doc(to, to, close);
                self.splice_doc(from, from, open);
            }
        }
        self.selection = selected;
        self.preferred_columns.clear();
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
        for byte in fresh_closers {
            self.bracket_closers.add(byte, close.as_bytes()[0]);
        }
        true
    }

    fn step_over_bracket_closers(&mut self, closer: u8) -> bool {
        let ranges = self.selection.ranges();
        if ranges.is_empty()
            || ranges.iter().any(|range| {
                range.anchor != range.head
                    || self.document.text.as_bytes().get(range.head) != Some(&closer)
                    || !self.bracket_closers.contains(range.head, closer)
            })
        {
            return false;
        }
        let old = self.selection.clone();
        self.bracket_closers.marks.retain(|mark| {
            mark.closer != closer || !old.ranges.iter().any(|range| range.head == mark.byte)
        });
        self.selection = Selection {
            main: old.main,
            ranges: old
                .ranges
                .into_iter()
                .map(|range| Sel::caret(range.head + 1))
                .collect(),
        };
        self.preferred_columns.clear();
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
        true
    }
}

#[cfg(test)]
mod tests;
