use rune::{Ime, TextEdit};

use super::bracket_pairs::{BracketCloser, BracketClosers};
pub use super::completion_model::Completion;
pub(crate) use super::completion_model::CompletionScope;

pub(super) const KEYWORDS: &[&str] = &[
    "ALL",
    "ALTER",
    "AND",
    "AS",
    "AVG",
    "BY",
    "CASE",
    "COUNT",
    "CREATE",
    "DELETE",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "FOREIGN",
    "FROM",
    "GROUP",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LIMIT",
    "MAX",
    "MIN",
    "NOT",
    "NULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "PRIMARY",
    "REFERENCES",
    "RIGHT",
    "SELECT",
    "SET",
    "SUM",
    "TABLE",
    "THEN",
    "UPDATE",
    "VALUES",
    "WHEN",
    "WHERE",
    "WITH",
];

/// One selection range. `head` is the caret. `anchor` is the other end. Equal means a caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    /// A range over `from..to` that keeps the source's direction: reversed
    /// sources stay `anchor > head`. Merging and comment edits both rewrite
    /// endpoints in place, and CodeMirror keeps the anchor/head shape.
    pub fn directed(reversed: bool, from: usize, to: usize) -> Self {
        if reversed {
            Self {
                anchor: to,
                head: from,
            }
        } else {
            Self {
                anchor: from,
                head: to,
            }
        }
    }

    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }
}

/// CodeMirror's `EditorSelection`: ranges plus which one is main.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub ranges: Vec<Sel>,
    pub main: usize,
}

impl Selection {
    pub fn single(at: usize) -> Self {
        Self {
            ranges: vec![Sel::caret(at)],
            main: 0,
        }
    }

    pub fn main(&self) -> Sel {
        self.ranges[self.main]
    }

    pub fn main_index(&self) -> usize {
        self.main
    }

    pub fn ranges(&self) -> &[Sel] {
        &self.ranges
    }

    pub fn len(&self) -> usize {
        self.ranges.len()
    }
}

/// One undo step: the document and selection before a change.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub doc: String,
    pub selection: Selection,
    bracket_closers: Vec<BracketCloser>,
}

/// How many insert and delete steps the editor remembers.
pub(super) const HISTORY_LIMIT: usize = 100;

/// How many keyword completions the canvas list shows at most.
pub(super) const COMPLETION_LIMIT: usize = 8;

#[derive(Debug)]
pub struct SqlEditor {
    pub(super) document: TextEdit,
    pub(super) bound_selection: Option<Selection>,
    pub selection: Selection,
    /// Marked text at the main caret. Not part of `doc` until commit.
    pub composition: Option<String>,
    pub focused: bool,
    pub(super) preferred_columns: Vec<usize>,
    pub(super) bracket_closers: BracketClosers,
    /// Undo and redo cover character insertion and deletion only.
    pub undo_stack: Vec<Snapshot>,
    pub redo_stack: Vec<Snapshot>,
    /// The Query-only find dock opens on demand; each draft owns its needle.
    pub(crate) goto_lease: Option<super::goto_line::Lease>,
    pub(super) goto_input: TextEdit,
    pub(super) document_revision: u64,
    pub(super) identity: std::rc::Rc<()>,
    pub(super) find_open: bool,
    pub(super) find_match_case: bool,
    pub(super) find_regex: bool,
    pub(super) regex_marks: Option<super::regex_paint::Cached>,
    pub(super) regex_error: Option<datazen_ui_api::native_query_regex::Error>,
    pub(super) find_whole_word: bool,
    pub(super) find_unsafe_range: bool,
    pub find_input: TextEdit,
    pub replace_input: TextEdit,
    /// The open completion list, if any.
    pub completion: Option<Completion>,
    pub(super) snippet_session: Option<super::builtin_snippets::Session>,
}

impl Default for SqlEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl SqlEditor {
    pub fn new() -> Self {
        let long = "x".repeat(180);
        let sample = format!(
            "-- customer lookup\nSELECT id, name FROM customers WHERE status = 'active' AND note = '{long}';\n"
        );
        Self::from_doc(sample)
    }

    pub fn from_doc(doc: impl Into<String>) -> Self {
        Self {
            document: TextEdit::new(doc.into()),
            bound_selection: None,
            selection: Selection::single(0),
            composition: None,
            focused: false,
            preferred_columns: Vec::new(),
            bracket_closers: BracketClosers::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            goto_lease: None,
            goto_input: TextEdit::new(String::new()),
            document_revision: 0,
            identity: std::rc::Rc::new(()),
            find_open: false,
            find_match_case: false,
            find_regex: false,
            regex_marks: None,
            regex_error: None,
            find_whole_word: false,
            find_unsafe_range: false,
            find_input: TextEdit::new(String::new()),
            replace_input: TextEdit::new(String::new()),
            completion: None,
            snippet_session: None,
        }
    }

    pub(crate) fn is_pristine_empty(&self) -> bool {
        self.document.text.is_empty()
            && self.composition().is_none()
            && self.undo_stack.is_empty()
            && self.redo_stack.is_empty()
    }

    pub fn doc(&self) -> &str {
        &self.document.text
    }

    pub(crate) fn revision(&self) -> u64 {
        self.document_revision
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// T1: the text of every non-empty range, joined by newlines the way a
    /// multi-caret copy works; empty when every range is a caret.
    pub fn selected_text(&self) -> String {
        self.selection
            .ranges()
            .iter()
            .filter(|range| range.from() != range.to())
            .map(|range| self.document.text[range.from()..range.to()].to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// T1: delete every non-empty range in one history step. All-caret
    /// selections are a no-op, so a plain Command-X never bites.
    pub fn cut_selection(&mut self) {
        if self.composition().is_some()
            || self
                .selection
                .ranges
                .iter()
                .all(|range| range.from() == range.to())
        {
            return;
        }
        self.push_history();
        self.change_by_range(|sel| (sel.from(), sel.to(), String::new()));
    }

    pub fn composition(&self) -> Option<&str> {
        self.document
            .preedit()
            .map(|(text, _)| text)
            .or(self.composition.as_deref())
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn focus(&mut self) {
        self.focused = true;
    }

    pub(crate) fn blur(&mut self) {
        self.focused = false;
        self.document.focused = false;
    }

    pub fn cursor_count(&self) -> usize {
        self.selection.len()
    }

    pub fn main_head(&self) -> usize {
        self.selection.main().head
    }

    /// Extra carets, not the main one. Byte offsets into `doc`.
    pub fn extra_carets(&self) -> Vec<usize> {
        self.selection
            .ranges
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.selection.main)
            .map(|(_, sel)| sel.head)
            .collect()
    }

    /// Put one caret at `byte`, replacing every range (a single selection).
    pub fn set_main_caret(&mut self, byte: usize) {
        self.preferred_columns.clear();
        self.completion_close();
        let at = boundary(&self.document.text, byte);
        self.selection = Selection::single(at);
        self.keep_bracket_closers_on_main_line();
    }

    /// Put one range selection (anchor, head) as the only range. Used by the
    /// SqlEditor component port (`toggleLineComment`/`insertAt` land a
    /// selection, CodeMirror's `selection: {anchor, head}` dispatch).
    pub fn set_main_selection(&mut self, anchor: usize, head: usize) {
        self.preferred_columns.clear();
        self.completion_close();
        let anchor = boundary(&self.document.text, anchor);
        let head = boundary(&self.document.text, head);
        self.selection = Selection {
            ranges: vec![Sel { anchor, head }],
            main: 0,
        };
        self.keep_bracket_closers_on_main_line();
    }

    /// Replace `from..to` with `text` (clamped to char boundaries, remapping
    /// the live ranges). The component port's `applyChange` entry; history
    /// bookkeeping stays with the caller, as with CodeMirror transactions.
    pub fn replace_range(&mut self, from: usize, to: usize, text: &str) {
        self.apply_change(from, to, text);
    }

    /// CodeMirror `addCursor`: a new caret, and it becomes the main range.
    pub fn add_cursor(&mut self, byte: usize) {
        self.preferred_columns.clear();
        self.completion_close();
        let at = boundary(&self.document.text, byte);
        if let Some(i) = self
            .selection
            .ranges
            .iter()
            .position(|r| r.anchor == at && r.head == at)
        {
            self.selection.main = i;
            self.keep_bracket_closers_on_main_line();
            return;
        }
        self.selection.ranges.push(Sel::caret(at));
        self.selection.main = self.selection.ranges.len() - 1;
        self.keep_bracket_closers_on_main_line();
    }

    pub fn add_cursor_at_end(&mut self) {
        self.add_cursor(self.document.text.len());
    }

    /// Same insertion at every range (`changeByRange`). A composition owns the caret, so
    /// typing does not also go into the document.
    pub fn insert(&mut self, text: &str) {
        if self.composition().is_some() || text.is_empty() {
            return;
        }
        self.push_history();
        self.change_by_range(|sel| (sel.from(), sel.to(), text.to_owned()));
    }

    pub fn backspace(&mut self) {
        self.delete_grapheme(false);
    }

    pub fn delete_forward(&mut self) {
        self.delete_grapheme(true);
    }

    /// Undo the last insert or delete; false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        self.preferred_columns.clear();
        self.completion_close();
        match self.undo_stack.pop() {
            Some(snapshot) => {
                self.redo_stack.push(Snapshot {
                    doc: std::mem::take(&mut self.document.text),
                    selection: self.selection.clone(),
                    bracket_closers: self.bracket_closers.snapshot(),
                });
                self.restore_snapshot(snapshot);
                true
            }
            None => false,
        }
    }

    /// Redo the last undone insert or delete; false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        self.preferred_columns.clear();
        self.completion_close();
        match self.redo_stack.pop() {
            Some(snapshot) => {
                self.undo_stack.push(Snapshot {
                    doc: std::mem::take(&mut self.document.text),
                    selection: self.selection.clone(),
                    bracket_closers: self.bracket_closers.snapshot(),
                });
                self.restore_snapshot(snapshot);
                true
            }
            None => false,
        }
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        self.snippet_session = None;
        self.document.text = snapshot.doc;
        self.document_revision = self.document_revision.wrapping_add(1);
        self.selection = snapshot.selection;
        self.bracket_closers
            .restore_survivors(snapshot.bracket_closers);
        self.keep_bracket_closers_on_main_line();
    }

    /// Find the next occurrence of `needle` from the main caret, wrapping around,
    /// and select it. False when the needle is missing or empty.
    pub fn find_next(&mut self, needle: &str) -> bool {
        if needle.is_empty() {
            return false;
        }
        let main = self.selection.main();
        let start = if main.from() != main.to()
            && self.document.text.get(main.from()..main.to()) == Some(needle)
        {
            main.to()
        } else {
            main.head
        };
        let found = self.document.text[start..]
            .find(needle)
            .map(|i| start + i)
            .or_else(|| self.document.text[..start].find(needle));
        match found {
            Some(at) => {
                self.preferred_columns.clear();
                self.selection = Selection {
                    ranges: vec![Sel {
                        anchor: at,
                        head: at + needle.len(),
                    }],
                    main: 0,
                };
                self.keep_bracket_closers_on_main_line();
                true
            }
            None => false,
        }
    }

    pub(super) fn find_previous_from_bar(&mut self) -> bool {
        if self.find_regex {
            return false;
        }
        let needle = self.find_input.text.clone();
        self.find_dock_literal(&super::plain_find::decode_input(&needle), false)
    }

    pub(crate) fn dismiss_find(&mut self) {
        self.find_open = false;
        self.regex_marks = None;
        self.regex_error = None;
        self.find_unsafe_range = false;
        self.find_input.focused = false;
        self.replace_input.focused = false;
    }

    /// Replace the main selection when it matches `needle`, then select the next
    /// occurrence. False when the selection is not a match.
    pub fn replace_current(&mut self, needle: &str, replacement: &str) -> bool {
        let main = self.selection.main();
        if needle.is_empty() || main.from() == main.to() {
            return false;
        }
        if self.document.text.get(main.from()..main.to()) != Some(needle) {
            return false;
        }
        self.push_history();
        self.apply_change(main.from(), main.to(), replacement);
        self.find_next(needle);
        true
    }

    /// Replace every occurrence of `needle`; returns how many landed.
    pub fn replace_all(&mut self, needle: &str, replacement: &str) -> usize {
        if needle.is_empty() {
            return 0;
        }
        let mut positions = Vec::new();
        let mut at = 0;
        while let Some(i) = self.document.text[at..].find(needle) {
            positions.push(at + i);
            at = at + i + needle.len();
        }
        if positions.is_empty() {
            return 0;
        }
        self.push_history();
        for from in positions.iter().rev() {
            self.apply_change(*from, from + needle.len(), replacement);
        }
        positions.len()
    }

    /// The find bar's Find: read the bar's needle.
    pub fn find_from_bar(&mut self) -> bool {
        if self.find_regex {
            return false;
        }
        let needle = self.find_input.text.clone();
        self.find_dock_literal(&super::plain_find::decode_input(&needle), true)
    }

    /// The find bar's Replace: select the next occurrence or edit the one
    /// already selected. True means the dock should reveal the selection.
    pub fn replace_current_from_bar(&mut self) -> bool {
        if self.find_regex {
            return false;
        }
        let needle = self.find_input.text.clone();
        let replacement = self.replace_input.text.clone();
        self.replace_next_literal(
            &super::plain_find::decode_input(&needle),
            &super::plain_find::decode_replacement(&replacement),
        )
    }

    /// The find bar's Replace all.
    pub fn replace_all_from_bar(&mut self) -> usize {
        if self.find_regex {
            return 0;
        }
        let needle = self.find_input.text.clone();
        let replacement = self.replace_input.text.clone();
        self.replace_all_dock_literal(
            &super::plain_find::decode_input(&needle),
            &super::plain_find::decode_replacement(&replacement),
        )
    }

    pub fn push_history(&mut self) {
        if self.undo_stack.len() >= HISTORY_LIMIT {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            doc: self.document.text.clone(),
            selection: self.selection.clone(),
            bracket_closers: self.bracket_closers.snapshot(),
        });
        self.redo_stack.clear();
    }

    /// `Ime::Preedit`. Empty ends the composition and leaves the document alone.
    pub fn preedit(&mut self, text: &str) {
        if text.is_empty() {
            self.document.cancel_composition();
        }
        self.completion_close();
        self.composition = if text.is_empty() {
            None
        } else {
            Some(text.to_owned())
        };
    }

    /// `Ime::Commit`: the composed string replaces the main range only. Other ranges are mapped
    /// through that change, which is what CodeMirror does when the input method updates the DOM.
    pub fn commit(&mut self, text: &str) {
        self.composition = None;
        if text.is_empty() {
            return;
        }
        let main = self.selection.main();
        let (from, to) = super::navigation::edit_range(&self.document.text, main);
        if self.document.text.get(from..to) != Some(text) {
            self.push_history();
            self.apply_change(from, to, text);
        }
    }

    pub fn on_ime(&mut self, ev: &Ime) -> bool {
        if !self.focused {
            return false;
        }
        match ev {
            Ime::Preedit(text, ..) => self.preedit(text),
            Ime::Commit(text) => self.commit(text),
            Ime::Select(range) => {
                if self.composition().is_none()
                    && range.start <= range.end
                    && self.document.text.is_char_boundary(range.start)
                    && self.document.text.is_char_boundary(range.end)
                {
                    self.set_main_selection(range.start, range.end);
                }
            }
            Ime::Disabled => self.preedit(""),
            Ime::Enabled => {}
        }
        true
    }

    pub fn change_by_range(&mut self, mut change: impl FnMut(Sel) -> (usize, usize, String)) {
        self.preferred_columns.clear();
        self.completion_close();
        let snapshot = self.selection.ranges.clone();
        let main_i = self.selection.main;
        let mut specs: Vec<(usize, usize, String, bool)> = snapshot
            .iter()
            .enumerate()
            .map(|(i, sel)| {
                let (from, to, text) = change(*sel);
                (from, to, text, i == main_i)
            })
            .collect();
        specs.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        let mut built: Vec<(bool, Sel)> = Vec::new();
        for (from, to, text, is_main) in specs {
            let from = boundary(&self.document.text, from);
            let to = boundary(&self.document.text, to.max(from));
            let end = from + text.len();
            self.splice_doc(from, to, &text);
            for (placed_main, sel) in &mut built {
                let _ = placed_main;
                let shift = text.len() as isize - (to - from) as isize;
                if sel.head >= to {
                    sel.head = (sel.head as isize + shift) as usize;
                    sel.anchor = (sel.anchor as isize + shift) as usize;
                }
            }
            built.push((is_main, Sel::caret(end)));
        }
        let main = built.iter().position(|(is_main, _)| *is_main).unwrap_or(0);
        self.selection.ranges = built.into_iter().map(|(_, sel)| sel).collect();
        self.selection.main = main;
        self.keep_bracket_closers_on_main_line();
    }

    pub(super) fn splice_doc(&mut self, from: usize, to: usize, text: &str) {
        if self
            .snippet_session
            .as_mut()
            .is_some_and(|session| !session.map_edit(from, to, text.len()))
        {
            self.snippet_session = None;
        }
        self.bracket_closers.map_edit(from, to, text.len());
        self.document.text.replace_range(from..to, text);
        self.document_revision = self.document_revision.wrapping_add(1);
    }

    pub fn apply_change(&mut self, from: usize, to: usize, text: &str) {
        self.preferred_columns.clear();
        self.completion_close();
        let from = boundary(&self.document.text, from);
        let to = boundary(&self.document.text, to.max(from));
        let new_len = text.len();
        self.splice_doc(from, to, text);
        let map = |pos: usize| -> usize {
            if pos < from {
                pos
            } else if pos > to {
                pos - (to - from) + new_len
            } else {
                from + new_len
            }
        };
        for sel in &mut self.selection.ranges {
            sel.anchor = map(sel.anchor);
            sel.head = map(sel.head);
        }
    }
}

pub(super) fn is_keyword(word: &str) -> bool {
    KEYWORDS
        .binary_search_by(|k| cmp_ignore_ascii_case(k, word))
        .is_ok()
}

pub(super) fn cmp_ignore_ascii_case(a: &str, b: &str) -> std::cmp::Ordering {
    a.as_bytes()
        .iter()
        .map(|c| c.to_ascii_uppercase())
        .cmp(b.as_bytes().iter().map(|c| c.to_ascii_uppercase()))
}

/// The byte offset where the word (identifier characters) before `head` starts.
pub(super) fn word_start(doc: &str, head: usize) -> usize {
    let bytes = doc.as_bytes();
    let mut i = head.min(doc.len());
    while i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') {
        i -= 1;
    }
    i
}

pub(super) fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack.len() >= prefix.len()
        && haystack.as_bytes()[..prefix.len()]
            .iter()
            .zip(prefix.as_bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

pub(super) fn boundary(text: &str, byte: usize) -> usize {
    text.floor_char_boundary(byte.min(text.len()))
}
