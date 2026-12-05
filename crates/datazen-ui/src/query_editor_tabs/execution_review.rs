//! Native SQLite Current/Selection preflight. The host remains authoritative
//! for read-only/Safe Mode and validates the same attachment at admission.
use std::rc::Rc;

use datazen_ui_api::{assess_classified_execution_risk, classify_risk, ExecutionRiskMode, SqlRiskClassification};
use rune::{row, text, El, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::{execution_ask::{self, AskOwner, Opener}, QueryEditorViewport};
use crate::{i18n::t, sql_editor::Selection, ui::{dialog::Dialog, kit::kit}, AppState};

const DIALOG: &str = "query-dangerous-review";
const CLOSE: &str = "query-dangerous-review-close";
const CANCEL: &str = "query-dangerous-review-cancel";
const CONFIRM: &str = "query-dangerous-review-confirm";

pub(crate) enum Guard {
    OutsideScope,
    Blocked,
    Scoped(AskOwner),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition { Block, Issue, Review }

fn disposition(sql: &str, safe_mode: Option<bool>, confirm: Option<bool>) -> Disposition {
    let assessment = classify_risk(sql);
    if assessment.statements.len() != 1 || assessment.classification == SqlRiskClassification::Unknown {
        return Disposition::Block;
    }
    let mode = ExecutionRiskMode {
        // The live host alone enforces the actual read-only role. An omitted
        // role here cannot grant execution privileges.
        safe_mode: safe_mode.unwrap_or(true),
        confirm_dangerous: confirm != Some(false),
        ..ExecutionRiskMode::default()
    };
    let risk = assess_classified_execution_risk(assessment, mode);
    if risk.hard_blocked { Disposition::Block }
    else if risk.needs_confirm { Disposition::Review }
    else { Disposition::Issue }
}

struct Pending {
    viewport: QueryEditorViewport,
    owner: AskOwner,
    editor_tab: u32,
    generation: u32,
    editor_identity: Rc<()>,
    revision: u64,
    selection: Selection,
    sql: String,
    opener: Opener,
}

impl Pending {
    fn same_focus_owner(&self, s: &AppState) -> bool {
        self.viewport.owns_current_query(s)
            && !s.database_row_er_foreground()
            && s.query_ask_owner().as_ref() == Some(&self.owner)
            && s.tabs.selected().is_some_and(|tab| tab.id == self.editor_tab)
    }

    fn owns(&self, s: &AppState) -> bool {
        self.same_focus_owner(s)
            && s.query_review_ready()
            && s.query_generation == self.generation
            && Rc::ptr_eq(s.sql.query_document_stamp().0, &self.editor_identity)
            && s.sql.query_document_stamp().1 == self.revision
            && s.sql.selection() == &self.selection
    }
}

// Pointer identity cannot alias an old button callback, even if a later
// review is of the same bytes. Consume before all confirmation checks.
#[derive(Default)]
pub(super) struct Review {
    pending: Option<(Rc<()>, Pending)>,
    focus: bool,
    epoch: u64,
}

impl Review {
    pub(super) fn clear(&mut self) {
        self.pending = None;
        self.focus = false;
    }

    fn arm(&mut self, draft: Pending) {
        self.epoch = self.epoch.wrapping_add(1);
        self.pending = Some((Rc::new(()), draft));
        self.focus = true;
    }

    fn take(&mut self, token: &Rc<()>) -> Option<Pending> {
        if !self.pending.as_ref().is_some_and(|(current, _)| Rc::ptr_eq(current, token)) {
            return None;
        }
        self.focus = false;
        self.pending.take().map(|(_, p)| p)
    }
}

impl AppState {
    pub(crate) fn sqlite_query_review_guard(&self, ask: Option<&AskOwner>) -> Guard {
        let attached = self.desktop.native_navigator_objects_attachment();
        let known_sqlite = match attached.as_ref() {
            Some(owner) if self.desktop_connection.as_deref() == Some(owner.connection.as_str()) => {
                owner.engine == "sqlite"
            }
            // A saved SQLite profile identifies a potentially affected route,
            // not permission to dispatch. Require the live owner below.
            _ => self.desktop.supports_native_query_stop()
                && self.desktop_connection.as_ref().is_some_and(|id| {
                    self.visible_connections().iter().any(|p| &p.id == id && p.engine == "sqlite")
                }),
        };
        if !known_sqlite { return Guard::OutsideScope; }
        match self.query_ask_owner() {
            Some(owner) if owner.attachment.engine == "sqlite"
                && ask.is_none_or(|expected| expected == &owner)
                && self.query_review_ready() => Guard::Scoped(owner),
            _ => Guard::Blocked,
        }
    }

    fn query_review_ready(&self) -> bool {
        !self.query_database_switch.busy()
            && self.connect_loading.is_none()
            && self.query_loading.is_none()
            && self.native_query.is_none()
            && self.sql.composition().is_none()
            && !self.database_row_er_foreground()
    }

    pub(crate) fn query_review_pending(&self) -> bool {
        self.query_editor_tabs.execution_review.pending.is_some()
    }

    fn sqlite_query_disposition(&self, sql: &str) -> Disposition {
        disposition(sql, self.desktop.read_native_safe_mode().ok(), self.desktop.confirm_dangerous_execution())
    }

    pub(crate) fn prepare_sqlite_query_review(
        &mut self, editor_tab: u32, sql: String, owner: AskOwner, opener: Opener,
    ) {
        let Some(viewport) = self.query_editor_viewport() else { return; };
        let (identity, revision) = self.sql.query_document_stamp();
        let p = Pending { viewport, owner, editor_tab, generation: self.query_generation,
            editor_identity: Rc::clone(identity), revision, selection: self.sql.selection().clone(), sql, opener };
        if !p.owns(self) { return; }
        // The resolver also handles whole-document caret position. Reparse
        // the actual payload to rule out invalid/ambiguous statement ranges.
        let canonical = execution_ask::canonical_ranges(&p.sql, self.desktop.editor_statement_ranges(&p.sql));
        if !canonical.is_ok_and(|rs| matches!(rs.as_slice(), [r] if p.sql.get(r.clone()).map(str::trim) == Some(p.sql.as_str()))) {
            self.query_action_notice("Could not verify the selected SQLite statement.");
            return;
        }
        match self.sqlite_query_disposition(&p.sql) {
            Disposition::Block => self.query_action_notice("Safe Mode blocked this statement or its execution risk could not be verified."),
            Disposition::Issue => self.issue_prepared_query(editor_tab, p.sql, Some(p.owner)),
            Disposition::Review => self.query_editor_tabs.execution_review.arm(p),
        }
    }

    pub(crate) fn focus_new_query_review(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.query_editor_tabs.execution_review.focus) {
            tx.focus(CLOSE, false);
        }
    }

    pub(crate) fn retire_stale_query_review(&mut self, tx: &mut Tx) -> bool {
        let Some((_, old)) = self.query_editor_tabs.execution_review.pending.as_ref() else { return false; };
        if old.owns(self) { return false; }
        let restore = old.same_focus_owner(self)
            && matches!(tx.focused(), Some(CLOSE | CANCEL | CONFIRM));
        let opener = old.opener;
        self.query_editor_tabs.execution_review.clear();
        if restore { self.restore_ask_opener(tx, opener); }
        true
    }

    fn finish_query_review(&mut self, tx: &mut Tx, token: &Rc<()>, approved: bool) {
        let Some(p) = self.query_editor_tabs.execution_review.take(token) else { return; };
        let owns = p.owns(self);
        if p.same_focus_owner(self) {
            self.restore_ask_opener(tx, p.opener);
        }
        if !approved || !owns { return; }
        let current = self.sql.query_execution_text(|doc| Some(execution_ask::canonical_ranges(
            doc, self.desktop.editor_statement_ranges(doc))));
        if current.ok().flatten().as_deref() != Some(p.sql.as_str()) {
            self.query_action_notice("The selected statement changed. Run again to review it.");
            return;
        }
        // A changed policy must not accidentally turn a once-reviewed draft
        // into exempt execution; use fresh Run to resolve policy changes.
        if self.sqlite_query_disposition(&p.sql) != Disposition::Review {
            self.query_action_notice("Query safety settings changed. Run again to review this statement.");
            return;
        }
        self.issue_prepared_query(p.editor_tab, p.sql, Some(p.owner));
    }
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    let r = &s.query_editor_tabs.execution_review;
    let Some((token, p)) = r.pending.as_ref() else { return; };
    if !p.owns(s) { return; }
    let k = kit(dark);
    let action = |approved| {
        let token = Rc::clone(token);
        move |s: &mut AppState, tx: &mut Tx| s.finish_query_review(tx, &token, approved)
    };
    let button = |label, id: &'static str, variant, approved| {
        let invoke = action(approved);
        let button = Button::new(label).variant(variant).control_size(ControlSize::Small)
            .build(k).key(id).on_press_tx(invoke.clone());
        crate::ui::dialog::focused_enter(button, id.to_owned(), invoke)
    };
    Dialog::new(DIALOG, t("query.editor.executionConfirm.highRiskTitle"))
        .open(true)
        .open_epoch(r.epoch)
        .width(560.0)
        .body_max_height(286.0)
        .child(text(t("query.editor.executionConfirm.highRiskMessage"))
            .key("query-dangerous-review-description").font(k.ty.text_small).color(k.c.text_base).wrap_anywhere())
        .child(text(p.sql.clone()).key("query-dangerous-review-sql").font(k.ty.mono)
            .color(k.c.text_base).w_full().min_w(0.0).wrap_anywhere())
        .footer(row().w_full().justify_end().gap(8.0)
            .child(button(t("common.cancel"), CANCEL, ButtonVariant::Ghost, false))
            .child(button(t("query.editor.executionConfirm.confirmExecute"), CONFIRM, ButtonVariant::Danger, true)))
        .on_close_tx_with_focused_enter(action(false))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sql_editor::SqlEditor, types::Section};
    use datazen_ui_api::{native_navigator_objects::Attachment, ColumnFilter, ColumnSort,
        ConnectionProfile, DesktopAdapter, NativeQueryDatabase, TablePage};
    use std::{cell::{Cell, RefCell}, ops::Range};

    const UNSAFE: &str = "UPDATE example SET v = 'review only'";
    const OTHER: &str = "DELETE FROM example";

    #[test]
    fn preference_only_exempts_after_authoritative_false_and_never_from_safe_mode() {
        assert!(disposition(UNSAFE, Some(false), None) == Disposition::Review);
        assert!(disposition(UNSAFE, Some(false), Some(false)) == Disposition::Issue);
        assert!(disposition(UNSAFE, Some(true), Some(false)) == Disposition::Block);
        assert!(disposition(UNSAFE, None, Some(false)) == Disposition::Block);
        assert!(disposition("SELECT 1", None, None) == Disposition::Issue);
        assert!(disposition("invalid sql", Some(false), Some(false)) == Disposition::Block);
        assert!(disposition("SELECT 1; SELECT 2", Some(false), Some(false)) == Disposition::Block);
    }

    type Calls = Rc<RefCell<Vec<(u32, String, NativeQueryDatabase, Attachment)>>>;
    struct Spy { calls: Calls, generation: Rc<Cell<u32>>, valid_parser: Rc<Cell<bool>> }

    impl DesktopAdapter for Spy {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(vec![]) }
        fn read_table_page(&mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>) -> Result<TablePage, String> { panic!("unexpected read") }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("unexpected write")
        }
        fn supports_native_query_stop(&self) -> bool { true }
        fn read_native_safe_mode(&self) -> Result<bool, String> { Ok(false) }
        fn editor_statement_ranges(&self, doc: &str) -> Option<Result<Vec<Range<usize>>, String>> {
            self.valid_parser.get().then(|| Ok(if doc.is_empty() {
                vec![]
            } else if let Some((left, _)) = doc.split_once(';') {
                vec![0..left.len(), left.len() + 1..doc.len()]
            } else {
                vec![0..doc.len()]
            }))
        }
        fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
            Some(NativeQueryDatabase { connection_id: "review-fixture".into(), database: "main".into() })
        }
        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(Attachment {
                connection: "review-fixture".into(), generation: self.generation.get(), attachment_token: "synthetic".into(),
                engine: "sqlite".into(), quote_char: '"', default_database: Some("main".into()),
                object_kinds: vec![], object_databases: vec![], database_counts: false,
                relation_reads: false, batch_export: false, sqlite_csv_import: false,
                server_status: false, process_list: false, terminate_process: false,
            })
        }
        fn begin_owned_native_query(&mut self, tab: u32, _: u32, sql: String, target: NativeQueryDatabase,
            attachment: Option<Attachment>, script: bool) -> bool {
            assert!(!script);
            self.calls.borrow_mut().push((tab, sql, target, attachment.expect("exact attachment")));
            true
        }
    }

    fn fixture() -> (AppState, Calls, Rc<Cell<u32>>, Rc<Cell<bool>>, u32) {
        let mut state = AppState::default();
        let calls = Calls::default();
        let generation = Rc::new(Cell::new(4));
        let valid = Rc::new(Cell::new(true));
        state.desktop = Box::new(Spy { calls: calls.clone(), generation: generation.clone(), valid_parser: valid.clone() });
        state.desktop_connection = Some("review-fixture".into());
        state.active = Section::Workspace;
        let tab = state.open_query_tab("Review fixture").unwrap();
        state.sql = SqlEditor::from_doc(UNSAFE);
        (state, calls, generation, valid, tab)
    }

    fn token(s: &AppState) -> Rc<()> {
        s.query_editor_tabs.execution_review.pending.as_ref().unwrap().0.clone()
    }

    #[test]
    fn production_current_dispatches_verified_bytes_to_spy_once_only_after_review() {
        let (mut s, calls, _, _, tab) = fixture();
        let mut tx = Tx::default();
        s.run_query_from(&mut tx, Opener::Toolbar);
        assert!(calls.borrow().is_empty());
        let cancelled = token(&s);
        s.finish_query_review(&mut tx, &cancelled, false);
        s.finish_query_review(&mut tx, &cancelled, true);
        assert!(calls.borrow().is_empty());

        s.run_query_from(&mut tx, Opener::Toolbar);
        let approved = token(&s);
        s.finish_query_review(&mut tx, &cancelled, true);
        assert!(s.query_review_pending());
        s.finish_query_review(&mut tx, &approved, true);
        s.finish_query_review(&mut tx, &approved, true);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, tab);
        assert_eq!(calls[0].1, UNSAFE);
        assert_eq!(calls[0].2.database, "main");
        assert_eq!(calls[0].3.generation, 4);
    }

    #[test]
    fn selection_review_holds_only_the_explicit_canonical_statement() {
        let (mut s, calls, _, _, _) = fixture();
        let mut tx = Tx::default();
        let lead = "SELECT 1; ";
        s.sql = SqlEditor::from_doc(format!("{lead}{UNSAFE}"));
        s.sql.set_main_selection(lead.len(), lead.len() + UNSAFE.len());
        s.run_query_from(&mut tx, Opener::Editor);
        let review = token(&s);
        assert!(calls.borrow().is_empty());
        assert_eq!(s.query_editor_tabs.execution_review.pending.as_ref().unwrap().1.sql, UNSAFE);
        s.finish_query_review(&mut tx, &review, true);
        assert_eq!(calls.borrow().as_slice()[0].1, UNSAFE);
    }

    #[test]
    fn editing_replacement_reconnect_and_missing_parser_do_not_issue() {
        let (mut s, calls, attachment, valid, _) = fixture();
        let mut tx = Tx::default();
        s.run_query();
        let stale = token(&s);
        s.sql.replace_range(0, UNSAFE.len(), OTHER);
        s.sql.replace_range(0, OTHER.len(), UNSAFE);
        s.finish_query_review(&mut tx, &stale, true);

        s.run_query();
        let stale = token(&s);
        s.sql = SqlEditor::from_doc(UNSAFE);
        s.finish_query_review(&mut tx, &stale, true);

        s.run_query();
        let stale = token(&s);
        attachment.set(5);
        s.finish_query_review(&mut tx, &stale, true);

        valid.set(false);
        s.run_query();
        assert!(!s.query_review_pending());
        assert!(calls.borrow().is_empty());
    }
}
