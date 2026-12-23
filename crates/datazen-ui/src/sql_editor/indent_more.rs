//! CodeMirror's Indent More for the focused Query draft. The React editor
//! mounts the default indentUnit (two spaces); there is no setting to read.
use std::collections::BTreeSet;

use super::{
    model::{Sel, Selection, SqlEditor},
    navigation::{following_line, line_bounds},
};

const INDENT: &str = "  ";

fn selected_line_starts(doc: &str, ranges: &[Sel]) -> Vec<usize> {
    let mut starts = BTreeSet::new();
    for sel in ranges {
        let mut line = line_bounds(doc, sel.from());
        let mut last = line_bounds(doc, sel.to());
        if sel.from() < sel.to() && last.start == sel.to() {
            // Selecting through a line break does not select the next line.
            last = line_bounds(doc, last.start - 1);
        }
        while line.start <= last.start {
            starts.insert(line.start);
            if line.start == last.start {
                break;
            }
            let Some(next) = following_line(doc, &line, true) else {
                break;
            };
            line = next;
        }
    }
    starts.into_iter().collect()
}

impl SqlEditor {
    pub(crate) fn indent_query_lines_more(&mut self) -> bool {
        if self.composition().is_some() {
            return false;
        }
        let starts = selected_line_starts(&self.document.text, self.selection.ranges());
        if starts.is_empty() {
            return false;
        }
        // Both ends associate after an insertion at their own byte, as in
        // CodeMirror. Keep the range direction and primary range identity.
        let map = |position: usize| {
            position + INDENT.len() * starts.partition_point(|start| *start <= position)
        };
        let ranges = self
            .selection
            .ranges()
            .iter()
            .map(|range| Sel {
                anchor: map(range.anchor),
                head: map(range.head),
            })
            .collect();
        let main = self.selection.main_index();
        self.push_history();
        for start in starts.into_iter().rev() {
            self.splice_doc(start, start, INDENT);
        }
        self.selection = Selection { ranges, main };
        self.preferred_columns.clear();
        self.completion_close();
        self.keep_bracket_closers_on_main_line();
        true
    }
}
