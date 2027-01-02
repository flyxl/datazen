use datazen_sql::sql_split::{is_comment_only_or_empty, split_sql_statements};

use super::model::SqlEditor;

impl SqlEditor {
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

    pub(crate) fn has_query_execution_selection(&self) -> bool {
        self.selection.ranges().iter().any(|range| {
            !self.document.text[range.from()..range.to()]
                .trim()
                .is_empty()
        })
    }

    pub(crate) fn query_execution_text(
        &self,
        resolve: impl FnOnce(&str) -> Option<Result<Vec<std::ops::Range<usize>>, String>>,
    ) -> Result<Option<String>, String> {
        self.query_execution_text_with(resolve, |source, range| source[range].trim().to_owned())
    }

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
            ranges.last().filter(|range| {
                self.document.text[range.end..]
                    .strip_prefix(';')
                    .is_some_and(|rest| rest.trim().is_empty())
            })
        });
        Ok(statement.map(|range| project(&self.document.text, range.clone())))
    }
}
