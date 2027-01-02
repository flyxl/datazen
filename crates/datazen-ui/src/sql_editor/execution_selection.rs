use datazen_sql::sql_split::{is_comment_only_or_empty, split_sql_statements};

use super::model::SqlEditor;

impl SqlEditor {
    /// Split the document into statements at semicolons: each non-empty segment's
    /// byte range, without its terminating semicolon. Empty segments are skipped.
    pub fn statements(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = 0;
        for (i, byte) in self.document.text.bytes().enumerate() {
            if byte == b';' {
                if !self.document.text[start..i].trim().is_empty() {
                    out.push((start, i));
                }
                start = i + 1;
            }
        }
        if !self.document.text[start..].trim().is_empty() {
            out.push((start, self.document.text.len()));
        }
        out
    }

    /// The statement the main caret is in: the first statement ending at or after
    /// the caret. A caret right after a semicolon picks the next statement; a
    /// caret past the last statement picks the last one. None when the document
    /// holds no statement.
    pub fn statement_at_cursor(&self) -> Option<String> {
        let head = self.selection.main().head;
        let statements = self.statements();
        statements
            .iter()
            .find(|(_, end)| head <= *end)
            .or_else(|| statements.last())
            .map(|(start, end)| self.document.text[*start..*end].trim().to_owned())
    }

    pub(crate) fn query_document_stamp(&self) -> (&std::rc::Rc<()>, u64) {
        (&self.identity, self.document_revision)
    }

    /// Blank selected ranges do not supply a SQL execution target.
    pub(crate) fn has_query_execution_selection(&self) -> bool {
        self.selection.ranges().iter().any(|range| {
            !self.document.text[range.from()..range.to()]
                .trim()
                .is_empty()
        })
    }

    /// Explicit nonblank text selection wins over the caret. The live host may supply
    /// dialect-exact byte ranges; the generic fallback is only used when it
    /// has not implemented an editor parser for the active connection.
    pub(crate) fn query_execution_text(
        &self,
        resolve: impl FnOnce(&str) -> Option<Result<Vec<std::ops::Range<usize>>, String>>,
    ) -> Result<Option<String>, String> {
        self.query_execution_text_with(resolve, |source, range| source[range].trim().to_owned())
    }

    /// Review projection over the verified statement framing.
    /// Its exclusive range end is the candidate outer separator. Never
    /// reframe or look past the exact source the resolver was given.
    pub(crate) fn review_execution_text(
        &self,
        resolve: impl FnOnce(&str) -> Result<Vec<std::ops::Range<usize>>, String>,
    ) -> Result<Option<String>, String> {
        self.query_execution_text_with(
            |source| Some(resolve(source)),
            |source, mut range| {
                if source.as_bytes().get(range.end) == Some(&b';') {
                    range.end += 1;
                }
                source[range].trim().to_owned()
            },
        )
    }

    fn query_execution_text_with(
        &self,
        resolve: impl FnOnce(&str) -> Option<Result<Vec<std::ops::Range<usize>>, String>>,
        project: impl FnOnce(&str, std::ops::Range<usize>) -> String,
    ) -> Result<Option<String>, String> {
        let mut selected = self
            .selection
            .ranges()
            .iter()
            .filter(|range| range.from() < range.to());
        let target = self
            .has_query_execution_selection()
            .then(|| selected.next())
            .flatten();
        if let Some(range) = target {
            if selected.next().is_some() {
                return Err("Select one SQL statement before running.".into());
            }
            let sql = self.document.text[range.from()..range.to()].trim();
            if let Some(ranges) = resolve(sql) {
                let ranges = ranges?;
                return match ranges.as_slice() {
                    [statement] => Ok(Some(project(sql, statement.clone()))),
                    _ => Err("Select one SQL statement before running.".into()),
                };
            }
            let count = split_sql_statements(sql)
                .iter()
                .filter(|statement| !is_comment_only_or_empty(statement))
                .count();
            return if count == 1 {
                Ok(Some(sql.to_owned()))
            } else {
                Err("Select one SQL statement before running.".into())
            };
        }

        let Some(ranges) = resolve(&self.document.text) else {
            return Ok(self.statement_at_cursor());
        };
        let ranges = ranges?;
        let head = self.selection.main().head;
        let statement = ranges.iter().find(|range| head <= range.end).or_else(|| {
            // The editor caret normally sits immediately after a trailing
            // semicolon typed by the user. Do not jump back across a later
            // comment or other non-whitespace text.
            ranges.last().filter(|range| {
                self.document.text[range.end..]
                    .strip_prefix(';')
                    .is_some_and(|rest| rest.trim().is_empty())
            })
        });
        Ok(statement.map(|range| project(&self.document.text, range.clone())))
    }
}
