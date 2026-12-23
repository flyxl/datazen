//! Insert the authored built-ins into the active Native Query draft.
//!
//! This is the narrow action shared with React: insert resolved defaults and
//! select the first numbered field. SELECT * also supports an active tabstop
//! session. Plain saved SQL is never parsed as a snippet.

use std::ops::Range;

use super::SqlEditor;

fn append(out: &mut String, s: &str, indent: &str) {
    for ch in s.chars() {
        out.push(ch);
        if ch == '\n' {
            out.push_str(indent);
        }
    }
}

fn resolve_authored_template(
    mut source: &str,
    indent: &str,
) -> Option<(String, Vec<Range<usize>>)> {
    let mut text = String::new();
    let mut fields = Vec::new();
    let mut last = 0;
    while let Some((literal, marked)) = source.split_once("${") {
        append(&mut text, literal, indent);
        let (field, rest) = marked.split_once('}')?;
        let Some((number, default)) = field.split_once(':') else {
            let terminal = field.parse::<u32>().ok()?;
            if fields.is_empty() || !rest.is_empty() || terminal <= last {
                return None;
            }
            fields.sort_by_key(|(number, _)| *number);
            fields.push((terminal, text.len()..text.len()));
            return Some((text, fields.into_iter().map(|(_, range)| range).collect()));
        };
        let number = number.parse::<u32>().ok()?;
        if number == 0 || default.is_empty() || default.contains(['$', '{', '}', '\n']) {
            return None;
        }
        let start = text.len();
        text.push_str(default);
        fields.push((number, start..text.len()));
        last = last.max(number);
        source = rest;
    }
    None // The seven authored templates always end at a terminal field.
}

fn select_all() -> &'static crate::components::sql_editor::snippets::types::SqlSnippetItem {
    crate::components::sql_editor::snippets::builtin_sql_snippets()
        .iter()
        .find(|item| item.id == "select-all")
        .expect("authored SELECT snippet")
}

#[derive(Debug)]
pub(super) struct Session {
    fields: Vec<Range<usize>>,
    active: usize,
}

impl Session {
    pub(super) fn map_edit(&mut self, from: usize, to: usize, len: usize) -> bool {
        let field = &mut self.fields[self.active];
        if from < field.start || to > field.end {
            return false;
        }
        field.end = field.end - (to - from) + len;
        for range in &mut self.fields[self.active + 1..] {
            range.start = range.start - (to - from) + len;
            range.end = range.end - (to - from) + len;
        }
        true
    }

    fn owns(&self, draft: &SqlEditor) -> bool {
        let field = &self.fields[self.active];
        let sel = draft.selection().main();
        draft.selection().len() == 1 && field.start <= sel.from() && sel.to() <= field.end
    }
}

pub(super) fn expand_select_all(draft: &mut SqlEditor) -> bool {
    let item = select_all();
    let sel = draft.selection().main();
    if draft.selection().len() != 1 || sel.anchor != sel.head {
        return false;
    }
    let Some(prefix) = draft.doc().get(..sel.head) else {
        return false;
    };
    // Scope this slice to a standalone SELECT snippet trigger on its own line:
    // no suffix rewrite inside an identifier, SQL string, or page of SQL.
    if !prefix
        .strip_suffix(&item.prefix)
        .is_some_and(|leading| leading.chars().all(|ch| matches!(ch, ' ' | '\t')))
        || !draft.doc()[sel.head..]
            .chars()
            .all(|ch| matches!(ch, ' ' | '\t'))
    {
        return false;
    }
    insert_at(
        draft,
        &item.template,
        sel.head - item.prefix.len()..sel.head,
    )
}

pub(super) fn step(draft: &mut SqlEditor, backward: bool) -> bool {
    let Some(mut session) = draft.snippet_session.take() else {
        return false;
    };
    if !session.owns(draft) || draft.composition().is_some() {
        return false;
    }
    if backward && session.active == 0 {
        draft.snippet_session = Some(session);
        return false;
    }
    session.active = if backward {
        session.active - 1
    } else {
        session.active + 1
    };
    let next = &session.fields[session.active];
    draft.set_main_selection(next.start, next.end);
    if session.active + 1 < session.fields.len() {
        draft.snippet_session = Some(session);
    }
    true
}

pub(crate) fn insert(draft: &mut SqlEditor, template: &str) -> bool {
    let sel = draft.selection().main();
    insert_at(draft, template, sel.from()..sel.to())
}

fn insert_at(draft: &mut SqlEditor, template: &str, replaced: Range<usize>) -> bool {
    if draft.composition().is_some() || draft.doc().get(replaced.clone()).is_none() {
        return false;
    }
    let from = replaced.start;
    let prefix = &draft.doc()[..from];
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let line = draft.doc()[line_start..]
        .split('\n')
        .next()
        .unwrap_or_default();
    let indent: String = line
        .chars()
        .take_while(|ch| matches!(ch, ' ' | '\t'))
        .collect();
    let Some((text, fields)) = resolve_authored_template(template, &indent) else {
        return false;
    };
    let fields: Vec<_> = fields
        .into_iter()
        .map(|r| from + r.start..from + r.end)
        .collect();

    draft.snippet_session = None;
    draft.push_history();
    draft.replace_range(from, replaced.end, &text);
    draft.set_main_selection(fields[0].start, fields[0].end);
    if template == select_all().template {
        draft.snippet_session = Some(Session { fields, active: 0 });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::sql_editor::snippets::builtin_sql_snippets;

    #[test]
    fn builtin_defaults_and_initial_ranges_are_the_exact_authored_templates() {
        let expected = [
            (
                "select-all",
                "SELECT *\nFROM table_name\nWHERE condition;",
                "table_name",
            ),
            (
                "select-columns",
                "SELECT columns\nFROM table_name;",
                "table_name",
            ),
            (
                "insert",
                "INSERT INTO table_name (columns)\nVALUES (values);",
                "table_name",
            ),
            (
                "update",
                "UPDATE table_name\nSET column = value\nWHERE condition;",
                "table_name",
            ),
            (
                "delete",
                "DELETE FROM table_name\nWHERE condition;",
                "table_name",
            ),
            (
                "join",
                "JOIN table_name ON table_name.id = other_table.fk_id",
                "table_name",
            ),
            (
                "count",
                "SELECT COUNT(1) AS total\nFROM table_name;",
                "table_name",
            ),
        ];
        let authored = builtin_sql_snippets();
        assert_eq!(authored.len(), expected.len());
        for (item, (id, sql, field)) in authored.iter().zip(expected) {
            let (got, first) = resolve_authored_template(&item.template, "").expect(id);
            assert_eq!(
                (item.id.as_str(), got.as_str(), &got[first[0].clone()]),
                (id, sql, field)
            );
        }
        let (indented, first) = resolve_authored_template(&authored[1].template, "  ").unwrap();
        assert_eq!(indented, "SELECT columns\n  FROM table_name;");
        assert_eq!(first[0].start, indented.find("table_name").unwrap());
    }

    #[test]
    fn select_prefix_and_fields_are_atomic_and_follow_utf8_edits() {
        let mut draft = SqlEditor::from_doc("  sel*");
        draft.set_main_caret(draft.doc().len());
        assert!(expand_select_all(&mut draft));
        assert_eq!(draft.selected_text(), "table_name");
        draft.insert("订单");
        assert!(step(&mut draft, false));
        assert_eq!(draft.selected_text(), "condition");
        assert!(step(&mut draft, true));
        assert_eq!(draft.selected_text(), "订单");
        assert!(step(&mut draft, false));
        assert!(step(&mut draft, false));
        assert!(draft.selected_text().is_empty());
        assert!(!step(&mut draft, true));
        assert!(draft.undo());
        assert!(draft.undo());
        assert_eq!(draft.doc(), "  sel*");
        assert!(!step(&mut draft, false));
    }

    #[test]
    fn inline_text_is_not_a_standalone_snippet_trigger() {
        let mut draft = SqlEditor::from_doc("SELECT 'sel*");
        draft.set_main_caret(draft.doc().len());
        assert!(!expand_select_all(&mut draft));
    }
}
