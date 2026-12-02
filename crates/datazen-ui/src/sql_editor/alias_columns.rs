//! Narrow worksheet metadata completion for a simple SQLite table alias.
use std::rc::Rc;

use datazen_ui_api::{AdapterJob, NativeStructureTarget};

use crate::AppState;
use super::{CompletionScope, SqlEditor};
use super::from_completion::identifier_continuation;

#[derive(Default)]
pub(crate) struct Controller {
    serial: u64,
    pending: Option<Lease>,
    shown: Option<Lease>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    start: usize,
    qualifier: String,
    prefix: String,
    relation: String,
    schema: Option<String>,
}

fn bare(s: &str) -> bool {
    let mut chars = s.bytes();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn parse(doc: &str, caret: usize) -> Option<Request> {
    if doc.len() > 8192 || doc.contains([';', '\'', '"', '`', '[', ']', '(', ')', ',', '\\', '$', '#'])
        || doc.contains("--") || doc.contains("/*") || doc.contains("*/")
    {
        return None;
    }
    let left = doc.get(..caret)?;
    let right = doc.get(caret..)?;
    if right.chars().next().is_some_and(identifier_continuation) { return None; }
    let mut before = left.split_whitespace();
    if !before.next()?.eq_ignore_ascii_case("SELECT") { return None; }
    let (qualifier, prefix) = before.next()?.split_once('.')?;
    if before.next().is_some() || !bare(qualifier) || !(prefix.is_empty() || bare(prefix))
        || !left.ends_with(prefix) || left.ends_with(char::is_whitespace)
    {
        return None;
    }
    let mut after = right.split_whitespace();
    if !after.next()?.eq_ignore_ascii_case("FROM") { return None; }
    let words: Vec<_> = after.collect();
    let mut found = None;
    for source in words.split(|word| word.eq_ignore_ascii_case("JOIN")) {
        let binding: Vec<_> = source.iter().take_while(|word| !word.eq_ignore_ascii_case("ON")).copied().collect();
        let (relation, alias) = match binding.as_slice() {
            [relation, marker, alias] if marker.eq_ignore_ascii_case("AS") => (*relation, *alias),
            [relation, alias] => (*relation, *alias),
            _ => return None,
        };
        if !bare(alias) { return None; }
        let (schema, table) = relation.split_once('.').map_or((None, relation), |(s,t)| (Some(s),t));
        if !bare(table) || schema.is_some_and(|s| !bare(s)) { return None; }
        if alias.eq_ignore_ascii_case(qualifier)
            && found.replace((schema.map(str::to_owned), table.to_owned())).is_some()
        {
            return None;
        }
    }
    let (schema, relation) = found?;
    Some(Request { start: caret - prefix.len(), qualifier: qualifier.into(), prefix: prefix.into(), relation, schema })
}

struct Lease {
    serial: u64,
    identity: Rc<()>,
    revision: u64,
    caret: usize,
    scope: CompletionScope,
    target: NativeStructureTarget,
    request: Request,
}

impl Lease {
    fn draft_matches(&self, editor: &SqlEditor) -> bool {
        Rc::ptr_eq(&self.identity, &editor.identity) && self.revision == editor.document_revision
            && editor.focused() && editor.composition().is_none() && editor.selection().len() == 1
            && editor.selection().main().anchor == self.caret && editor.main_head() == self.caret
            && parse(editor.doc(), self.caret).as_ref() == Some(&self.request)
    }

    fn matches(&self, state: &AppState) -> bool {
        self.draft_matches(&state.sql)
            && state.native_from_completion_scope().as_ref() == Some(&self.scope)
            && state.desktop_catalog.as_ref().is_some_and(|catalog| self.target.is_present_in(catalog))
            && !state.result_focused && state.query_snippet_menu_owner().is_none()
    }
}

impl Controller {
    fn take_matching(&mut self, serial: u64, target: &NativeStructureTarget) -> Option<Lease> {
        if !self.pending.as_ref().is_some_and(|job| job.serial == serial && &job.target == target) {
            return None;
        }
        self.pending.take()
    }
}

impl AppState {
    pub(crate) fn retire_alias_columns(&mut self, owns_focus: bool) -> bool {
        let pending_stale = self.query_alias_columns.pending.as_ref()
            .is_some_and(|lease| !owns_focus || !lease.matches(self));
        if pending_stale { self.query_alias_columns.pending = None; }
        let popup_stale = self.query_alias_columns.shown.as_ref()
            .is_some_and(|lease| !owns_focus || !lease.matches(self));
        if popup_stale {
            self.query_alias_columns.shown = None;
            if self.sql.alias_completion_serial().is_some() { self.sql.completion_close(); }
        }
        popup_stale
    }

    pub(crate) fn cancel_pending_alias_columns(&mut self) {
        self.query_alias_columns.pending = None;
    }

    pub(crate) fn request_alias_columns(&mut self, explicit: bool) -> bool {
        self.query_alias_columns.pending = None;
        self.query_alias_columns.shown = None;
        let Some(scope) = self.native_from_completion_scope()
            .filter(|scope| self.native_completion_has_verified_sqlite_dialect(scope))
        else { return false; };
        let editor = &self.sql;
        let caret = editor.main_head();
        if editor.selection().len() != 1 || editor.selection().main().anchor != caret
            || !editor.focused() || editor.composition().is_some()
        {
            return false;
        }
        let Some(request) = parse(editor.doc(), caret) else { return false; };
        if request.prefix.is_empty() && !explicit { return false; }
        self.sql.completion_close();
        let Some(catalog) = &self.desktop_catalog else { return true; };
        let mut tables = catalog.databases.iter().filter(|db| db.name == scope.target.database)
            .flat_map(|db| &db.schemas)
            .filter(|schema| request.schema.as_deref().is_none_or(|s| s.eq_ignore_ascii_case(&schema.name)))
            .flat_map(|schema| schema.tables.iter().filter(|t| t.eq_ignore_ascii_case(&request.relation))
                .map(move |table| (&schema.name, table)));
        let Some((schema, table)) = tables.next() else { return true; };
        if tables.next().is_some() { return true; }
        let target = NativeStructureTarget {
            connection: scope.target.connection_id.clone(), session: scope.session_generation,
            database: scope.target.database.clone(), schema: schema.clone(), table: table.clone(),
        };
        drop(tables);
        let Some(serial) = self.query_alias_columns.serial.checked_add(1) else { return true; };
        self.query_alias_columns.serial = serial;
        if self.desktop.begin_job(AdapterJob::ReadQueryCompletionColumns { serial, target: target.clone() }) {
            self.query_alias_columns.pending = Some(Lease {
                serial, identity: self.sql.identity.clone(), revision: self.sql.document_revision,
                caret, scope, target, request,
            });
        }
        true
    }

    pub(crate) fn finish_alias_columns(&mut self, serial: u64, target: NativeStructureTarget, result: Result<Vec<String>, String>) {
        let Some(lease) = self.query_alias_columns.take_matching(serial, &target) else { return; };
        if !lease.matches(self) { return; }
        let Ok(columns) = result else { return; };
        let policy = self.editor_completion_quote_policy();
        self.sql.show_alias_columns(serial, lease.scope.clone(), lease.request.start,
            &lease.request.prefix, columns, policy);
        self.query_alias_columns.shown = Some(lease);
    }

    pub(crate) fn alias_completion_current(&self, serial: u64) -> bool {
        self.query_alias_columns.shown.as_ref().is_some_and(|lease| lease.serial == serial && lease.matches(self))
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::NativeQueryDatabase;

    const SQL: &str = "SELECT c.cust FROM customers AS c JOIN orders o ON c.id = o.id";

    fn make_lease(editor: &SqlEditor, serial: u64, tab: u32) -> Lease {
        let caret = editor.main_head();
        Lease {
            serial, identity: editor.identity.clone(), revision: editor.document_revision,
            caret, request: parse(editor.doc(), caret).unwrap(),
            scope: CompletionScope { tab_id: tab, session_generation: 1,
                target: NativeQueryDatabase { connection_id: "fixture".into(), database: "main".into() } },
            target: NativeStructureTarget { connection: "fixture".into(), session: 1, database: "main".into(),
                schema: "main".into(), table: "customers".into() },
        }
    }

    #[test]
    fn resolves_only_the_unique_alias_and_exact_prefix_in_a_simple_projection() {
        let caret = SQL.find(" FROM").unwrap();
        let hit = parse(SQL, caret).unwrap();
        assert_eq!((&*hit.qualifier, &*hit.relation, &SQL[hit.start..caret]), ("c", "customers", "cust"));
        for source in [
            "SELECT c.cust FROM customers c JOIN orders c ON c.id = c.id",
            "SELECT c.cust FROM orders o WHERE o.id = 1",
            "SELECT c.cust FROM [customers] c",
            "SELECT c.cust FROM (SELECT * FROM customers) c",
            "-- SELECT c.cust FROM customers c",
        ] {
            assert!(parse(source, source.find(" FROM").unwrap()).is_none(), "{source}");
        }
        assert!(parse(SQL, caret - 1).is_none(), "do not replace half an identifier");
    }

    #[test]
    fn rejects_old_response_wrong_target_editor_selection_and_revision() {
        let caret = SQL.find(" FROM").unwrap();
        let mut editor = SqlEditor::from_doc(SQL);
        editor.focus();
        editor.set_main_caret(caret);
        let target = make_lease(&editor, 1, 4).target;
        let mut controller = Controller { serial: 2, pending: Some(make_lease(&editor, 2, 4)), shown: None };
        assert!(controller.take_matching(1, &target).is_none(), "older request cannot consume latest pending");
        let bad = NativeStructureTarget { schema: "other".into(), ..target.clone() };
        assert!(controller.take_matching(2, &bad).is_none());
        let lease = controller.take_matching(2, &target).unwrap();
        assert!(lease.draft_matches(&editor));
        let mut replacement_tab = SqlEditor::from_doc(SQL);
        replacement_tab.focus();
        replacement_tab.set_main_caret(caret);
        assert!(!lease.draft_matches(&replacement_tab), "a different tab has its own draft identity");
        editor.set_main_selection(caret - 1, caret);
        assert!(!lease.draft_matches(&editor));
        editor.set_main_caret(caret);
        editor.insert("x");
        assert!(editor.undo());
        assert!(!lease.draft_matches(&editor), "an undo increments the revision even if text matches");
    }

    #[test]
    fn empty_catalog_reply_does_not_publish_a_popup() {
        use datazen_ui_api::NativeEditorCompletionQuotePolicy::Always;
        let caret = SQL.find(" FROM").unwrap();
        let mut editor = SqlEditor::from_doc(SQL);
        editor.set_main_caret(caret);
        let lease = make_lease(&editor, 2, 4);
        editor.show_alias_columns(2,lease.scope.clone(),lease.request.start,"cust",Vec::new(),Always);
        assert!(!editor.has_completion());
        editor.show_alias_columns(2,lease.scope,lease.request.start,"cust",vec!["order_id".into(),"customer_name".into()],Always);
        assert_eq!(editor.completion_items(), ["\"customer_name\""]);
        editor.completion_accept_index(0);
        assert_eq!(editor.doc(), SQL.replacen("c.cust", "c.\"customer_name\"", 1));
        assert!(editor.undo());
        assert_eq!(editor.doc(), SQL);
    }
}
