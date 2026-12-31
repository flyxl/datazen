//! Port of `components/sql-editor/format/formatEditorDocument.ts` (T220,
//! split) — the selection-aware SQL beautifier's edit calculation.
//!
//! The formatter itself runs in the host worker (`lib/sqlFormat.ts`,
//! T615): the editor leases a snapshot, the host formats it, and the
//! completed job hands the formatted text back here. This module only
//! decides the one [`FormatEdit`] (the `view.dispatch({changes,
//! selection})`) both callers apply — the editor's async format job and
//! the workflow page's synchronous format step.
//!
//! ## What maps where
//!
//! - The selection branch re-applies the block's own leading indentation
//!   (`leadingIndentOf` — only when the selection starts its line) so a
//!   formatted block keeps sitting at the depth the user selected it
//!   at, and keeps the block highlighted (`anchor = from`, `head =
//!   from + len`) — the user's next action is usually to re-run it.
//! - The whole-document branch anchors the cursor to the statement it
//!   was in ([`map_cursor_by_statement`]): reformatting rewrites every
//!   offset, so a raw offset would drop the cursor in an unrelated
//!   statement and make the viewport jump; a clamped offset is the
//!   fallback when the statement count changes. The formatting-only
//!   anchor projection follows the React statement scanner/ranges; it
//!   is not the Native driver's query-execution splitter.

use std::borrow::Cow;

mod statement_anchors;
pub(crate) use self::statement_anchors::context_statement_text;
use self::statement_anchors::map_cursor_by_statement;

/// The one `view.dispatch` the command decided on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatEdit {
    /// The replaced range.
    pub from: usize,
    pub to: usize,
    /// The inserted text.
    pub insert: String,
    /// `selection.anchor`.
    pub anchor: usize,
    /// `selection.head`.
    pub head: usize,
}

pub(crate) fn project_lf(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// `formatEditorDocument`'s edit calculation for a completed formatter
/// run: the selection when one exists, otherwise the whole document.
/// `None` when there is nothing to format or it changes nothing. The
/// worker does not get caret, indent, or editor state.
pub fn format_editor_output(
    doc: &str,
    from: usize,
    to: usize,
    cursor: usize,
    formatted: String,
    limit: usize,
) -> Option<FormatEdit> {
    if formatted.len() > limit {
        return None;
    }
    if from == to {
        let original = project_lf(doc);
        if formatted == original.as_ref() {
            return None;
        }
        let cursor = doc.floor_char_boundary(cursor.min(doc.len()));
        let cursor = project_lf(&doc[..cursor]).len();
        let anchor = map_cursor_by_statement(&original, &formatted, cursor);
        return Some(FormatEdit {
            from: 0,
            to: doc.len(),
            insert: formatted,
            anchor,
            head: anchor,
        });
    }

    let original = project_lf(doc.get(from..to)?);
    if formatted == original.as_ref() {
        return None;
    }
    let indent = leading_indent_of(doc, from);
    let insert = if indent.is_empty() {
        formatted
    } else {
        reindent_checked(&formatted, indent, limit)?
    };
    if insert == original.as_ref() {
        return None;
    }
    Some(FormatEdit {
        from,
        to,
        anchor: from,
        head: from.checked_add(insert.len())?,
        insert,
    })
}

/// `leadingIndentOf`: the line's start-to-selection prefix, but only
/// when it is all whitespace — a mid-line selection owns no indent.
fn leading_indent_of(doc: &str, from: usize) -> &str {
    let line_start = doc[..from.min(doc.len())]
        .rfind(['\r', '\n'])
        .map_or(0, |i| i + 1);
    let prefix = &doc[line_start..from.min(doc.len())];
    if !prefix.is_empty() && prefix.chars().all(|c| c == ' ' || c == '\t') {
        prefix
    } else {
        ""
    }
}

/// `reindent`: the first line and empty lines keep their depth; every
/// other line gains the indent.
fn reindent_checked(text: &str, indent: &str, limit: usize) -> Option<String> {
    // Raw job output alone is not the upper bound: restoring an imported
    // document's long indentation could amplify a multiline result.
    let nested = text
        .split('\n')
        .skip(1)
        .filter(|line| !line.is_empty())
        .count();
    let bytes = nested.checked_mul(indent.len())?.checked_add(text.len())?;
    if bytes > limit {
        return None;
    }
    let mut output = String::with_capacity(bytes);
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
            if !line.is_empty() {
                output.push_str(indent);
            }
        }
        output.push_str(line);
    }
    Some(output)
}
