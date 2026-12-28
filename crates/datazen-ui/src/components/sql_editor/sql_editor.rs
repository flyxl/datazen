//! Editor handle and update events for the React SQL editor contract.
//! The workspace renders the active document directly via Rune Kit's CodeEditor.

use rune::{KeyEvent, Tx};

pub use super::contracts::{CompletionQuotePolicy, ExecutionStatus};
use super::lib_helpers::parse_qualified_path_parents;
use super::sql_editor_context_menu::toggle_sql_line_comments;
use crate::sql_editor::{self, SqlEditor};

/// What [`on_key`] reports back, mirroring the React callback props:
/// `onChange`, `onSelectionChange`, `onQualifiedPath`, `onExecute`,
/// `onExecuteAll`, `onSaveQuery`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEvent {
    /// `onChange(value)` — the document changed by an edit.
    Changed(String),
    /// `onSelectionChange(selection)` — empty string means no selected text.
    SelectionChanged(String),
    /// `onQualifiedPath(parents)` — the qualified path parents changed.
    QualifiedPath(Vec<String>),
    /// `onExecute` (Mod-Enter).
    Execute,
    /// `onExecuteAll` (Mod-Shift-Enter).
    ExecuteAll,
    /// `onSaveQuery` (Mod-S).
    SaveQuery,
}

/// `StartExecutionEffect` payload, pinned to the document version at start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionMark {
    pub target_range: Option<(usize, usize)>,
    pub document_version: u64,
}

// ---------------------------------------------------------------------------
// State + handle (the `SqlEditorHandle` surface, 1:1)
// ---------------------------------------------------------------------------

/// Stateful assembly: the engine model plus the fields the React component
/// kept in refs (`documentVersionField`, execution effects, `lastParentsRef`).
#[derive(Debug)]
pub struct SqlEditorState {
    /// The CodeMirror-equivalent engine model.
    pub editor: SqlEditor,
    /// `documentVersionField`: bumped by external value replacement only,
    /// exactly where React dispatches `BumpDocumentVersion`.
    document_version: u64,
    /// `executionStateField`: `Some` while a statement is executing.
    execution: Option<ExecutionMark>,
    /// `lastParentsRef`: the last qualified-path parents reported.
    last_parents: Vec<String>,
}

impl Default for SqlEditorState {
    fn default() -> Self {
        Self::new(SqlEditor::from_doc(String::new()))
    }
}

impl SqlEditorState {
    pub fn new(editor: SqlEditor) -> Self {
        let mut state = Self {
            editor,
            document_version: 0,
            execution: None,
            last_parents: Vec::new(),
        };
        // React's mount effect seeds `lastParentsRef` and fires the initial
        // `onQualifiedPath`; hosts read the same value via `mount_parents`.
        state.last_parents =
            parse_qualified_path_parents(state.editor.doc(), state.editor.main_head());
        state
    }

    /// The initial `onQualifiedPath` payload the mount effect fires.
    pub fn mount_parents(&self) -> &[String] {
        &self.last_parents
    }

    // ---- handle methods (contracts.ts `SqlEditorHandle`) ----

    /// `getSelection`: the text of the selection, `""` for a plain caret.
    pub fn get_selection(&self) -> String {
        self.editor.selected_text()
    }

    /// `toggleLineComment`: toggle `-- ` on the selected lines (or the line
    /// holding the caret), then select the replaced region.
    pub fn toggle_line_comment(&mut self) {
        let sel = self.editor.selection().main();
        let (from, to) = line_bounds(self.editor.doc(), sel.from(), sel.to());
        let original = self.editor.doc()[from..to].to_string();
        let next = toggle_sql_line_comments(&original);
        if next == original {
            return;
        }
        self.editor.replace_range(from, to, &next);
        self.editor.set_main_selection(from, from + next.len());
    }

    /// `insertAt(text, pos)`: replace an empty document, or insert with the
    /// React newline padding rules and land the caret after the insertion.
    pub fn insert_at(&mut self, text: &str, pos: Option<usize>) {
        let doc = self.editor.doc();
        if doc.trim().is_empty() {
            let doc_len = doc.len();
            let caret = text.len();
            self.editor.replace_range(0, doc_len, text);
            self.editor.set_main_selection(caret, caret);
            return;
        }
        let doc_len = doc.len();
        let target = pos.map_or(doc_len, |p| p.min(doc_len));
        let before = &doc[..target];
        let after = &doc[target..];
        let prefix = if !before.is_empty() && !before.ends_with("\n\n") {
            if before.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            }
        } else {
            ""
        };
        let suffix = if !after.is_empty() && !after.starts_with("\n\n") {
            if after.starts_with('\n') {
                "\n"
            } else {
                "\n\n"
            }
        } else {
            ""
        };
        let insert = format!("{prefix}{text}{suffix}");
        let caret = target + insert.len();
        self.editor.replace_range(target, target, &insert);
        self.editor.set_main_selection(caret, caret);
    }

    /// `getDocumentVersion`.
    pub fn get_document_version(&self) -> u64 {
        self.document_version
    }

    /// `getDocument`.
    pub fn get_document(&self) -> &str {
        self.editor.doc()
    }

    /// `rawInsert(text, pos)`: insert without newline padding.
    pub fn raw_insert(&mut self, text: &str, pos: usize) {
        let doc_len = self.editor.doc().len();
        let target = pos.min(doc_len);
        let caret = target + text.len();
        self.editor.replace_range(target, target, text);
        self.editor.set_main_selection(caret, caret);
    }

    /// `focus`.
    pub fn focus(&mut self) {
        self.editor.focus();
    }

    /// `formatDocument`: format the selection, or the whole document when
    /// nothing is selected. The formatter is injected; the
    /// selection-reindent and statement-anchored cursor mapping are
    /// T220's `format_editor_document` port (this method is the
    /// infallible-formatter shorthand — a formatter that cannot reject).
    pub fn format_document(&mut self, formatter: &dyn Fn(&str) -> String) -> bool {
        self.format_document_with(
            None,
            super::format_editor_document::PartialSqlFormatOptions::default(),
            &|sql, _database_type, _options| Ok(formatter(sql)),
        )
    }

    /// The full `formatEditorDocument` seam: the dialect, the partial
    /// options overlay and a formatter that may reject (sql-formatter
    /// throws on syntax it cannot parse; the buffer stays untouched).
    pub fn format_document_with(
        &mut self,
        database_type: Option<&str>,
        options: super::format_editor_document::PartialSqlFormatOptions,
        format_sql: super::format_editor_document::FormatSql<'_>,
    ) -> bool {
        self.editor
            .format_draft_with(database_type, options, format_sql)
    }

    /// `insertSnippet(template)`: replace the selection with the template.
    /// Tabstop navigation (React `snippet()` sessions) is the snippets task's
    /// seam; the caret lands after the template here.
    pub fn insert_snippet(&mut self, template: &str) {
        let sel = self.editor.selection().main();
        let caret = sel.from() + template.len();
        self.editor.replace_range(sel.from(), sel.to(), template);
        self.editor.set_main_selection(caret, caret);
        self.editor.focus();
    }

    /// `getCursorOffset`.
    pub fn get_cursor_offset(&self) -> usize {
        self.editor.main_head()
    }

    // ---- effects (the React `useEffect` reconfiguration layer) ----

    /// The `[value]` effect: replace the document when it differs from the
    /// external value, bumping `document_version` (`BumpDocumentVersion`).
    pub fn set_value(&mut self, value: &str) {
        if self.editor.doc() == value {
            return;
        }
        let len = self.editor.doc().len();
        self.editor.replace_range(0, len, value);
        self.document_version += 1;
        self.editor.set_main_selection(value.len(), value.len());
        self.refresh_parents();
    }

    /// The execution-state effect: `StartExecutionEffect` pins the document
    /// version; `FinishExecutionEffect` (idle or cancelling) clears the mark.
    pub fn set_execution(&mut self, status: ExecutionStatus, range: Option<(usize, usize)>) {
        match status {
            ExecutionStatus::Running => {
                self.execution = Some(ExecutionMark {
                    target_range: range,
                    document_version: self.document_version,
                });
            }
            ExecutionStatus::Idle | ExecutionStatus::Cancelling => {
                self.execution = None;
            }
        }
    }

    /// The running mark, if any (gutter-spinner state in React).
    pub fn execution_mark(&self) -> Option<ExecutionMark> {
        self.execution
    }

    /// `lastParentsRef`.
    pub fn last_parents(&self) -> &[String] {
        &self.last_parents
    }

    /// Recompute the qualified-path parents; `Some(parents)` when they
    /// changed, mirroring the update listener's guard.
    fn refresh_parents(&mut self) -> Option<Vec<String>> {
        let parents = parse_qualified_path_parents(self.editor.doc(), self.editor.main_head());
        if parents == self.last_parents {
            return None;
        }
        self.last_parents = parents.clone();
        Some(parents)
    }
}

/// Byte bounds of the lines spanned by `from..to`, the `lineAt` pair from the
/// React `toggleLineComment` handle method.
fn line_bounds(doc: &str, from: usize, to: usize) -> (usize, usize) {
    let line_start =
        |pos: usize| -> usize { doc[..pos.min(doc.len())].rfind('\n').map_or(0, |i| i + 1) };
    let line_end = |pos: usize| -> usize {
        let pos = pos.min(doc.len());
        doc[pos..].find('\n').map_or(doc.len(), |i| pos + i)
    };
    let start = line_start(from);
    // React: `to > from ? to - 1 : to` so a selection ending exactly at a
    // line start does not pull the following line in.
    let end_pos = if to > from { to.saturating_sub(1) } else { to };
    (start, line_end(end_pos))
}

// ---------------------------------------------------------------------------
// Key routing: base keymap + engine + update listener
// ---------------------------------------------------------------------------

fn update_events(
    state: &mut SqlEditorState,
    doc_before: &str,
    selection_before: &str,
) -> Vec<EditorEvent> {
    let mut events = Vec::new();
    let doc_after = state.editor.doc();
    if doc_after != doc_before {
        events.push(EditorEvent::Changed(doc_after.to_string()));
    }
    let selection_after = state.editor.selected_text();
    if selection_after != selection_before {
        events.push(EditorEvent::SelectionChanged(selection_after));
    }
    if let Some(parents) = state.refresh_parents() {
        events.push(EditorEvent::QualifiedPath(parents));
    }
    events
}

/// The port of the React event plumbing: `createBaseEditorExtensions`' keymap
/// (Mod-Enter / Mod-Shift-Enter / Mod-S), the engine's editing keys, and the
/// update listener (`onChange` / `onSelectionChange` / `onQualifiedPath`).
/// Returns `(consumed, events)`.
pub fn on_key(state: &mut SqlEditorState, ev: &KeyEvent, tx: &mut Tx) -> (bool, Vec<EditorEvent>) {
    if !state.editor.focused() || state.editor.composition().is_some() {
        return (false, Vec::new());
    }
    // Base keymap. Order matters: Mod-Shift-Enter before Mod-Enter.
    if matches!(ev.key, rune::Key::Enter) && ev.mods.cmd && ev.mods.shift {
        return (true, vec![EditorEvent::ExecuteAll]);
    }
    if matches!(ev.key, rune::Key::Enter) && ev.mods.cmd {
        return (true, vec![EditorEvent::Execute]);
    }
    if ev.is_command('s') {
        return (true, vec![EditorEvent::SaveQuery]);
    }
    let doc_before = state.editor.doc().to_string();
    let selection_before = state.editor.selected_text();
    let consumed = sql_editor::on_key(&mut state.editor, ev, tx);
    if !consumed {
        return (false, Vec::new());
    }
    (true, update_events(state, &doc_before, &selection_before))
}
