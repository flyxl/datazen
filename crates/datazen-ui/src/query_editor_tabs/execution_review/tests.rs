use super::*;
use crate::support::sql_dialects::sqlite_transaction_control;
use crate::{sql_editor::SqlEditor, types::Section};
use datazen_ui_api::{
    native_navigator_objects::Attachment, ColumnFilter, ColumnSort, ConnectionProfile,
    DesktopAdapter, NativeQueryDatabase, TablePage,
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

const SQLITE_TRANSACTION_NOTICE: &str = "Transaction-control SQL is unavailable in this SQLite editor because it cannot guarantee the same database session across runs.";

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
struct Spy {
    calls: Calls,
    generation: Rc<Cell<u32>>,
    valid_parser: Rc<Cell<bool>>,
    largest_witness_knobs: Option<Rc<Cell<(bool, bool)>>>,
}

datazen_ui_api::default_desktop_ports!(Spy, except PreferencesPort, QueryPort);

impl datazen_ui_api::ports::ConnectionPort for Spy {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }

    fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
        Some(Attachment {
            connection: "review-fixture".into(),
            generation: self.generation.get(),
            attachment_token: "synthetic".into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("main".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: false,
            batch_export: false,
            file_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        })
    }
}

impl datazen_ui_api::ports::PreferencesPort for Spy {
    fn read_native_safe_mode(&self) -> Result<bool, String> {
        Ok(self
            .largest_witness_knobs
            .as_ref()
            .is_some_and(|values| values.get().0))
    }
}

impl datazen_ui_api::ports::QueryPort for Spy {
    fn supports_native_query_stop(&self) -> bool {
        true
    }

    fn confirm_dangerous_execution(&self) -> Option<bool> {
        self.largest_witness_knobs.as_ref().map(|_| true)
    }

    fn editor_statement_ranges(&self, doc: &str) -> Option<Result<Vec<Range<usize>>, String>> {
        self.valid_parser.get().then(|| {
            Ok(if doc == format!(" {UNSAFE}; SELECT 1;;") {
                let shifted = self
                    .largest_witness_knobs
                    .as_ref()
                    .is_some_and(|values| values.get().1);
                vec![
                    usize::from(shifted)..UNSAFE.len() + 1,
                    UNSAFE.len() + 2..doc.len() - 2,
                ]
            } else if doc.is_empty() {
                vec![]
            } else if let Some((left, _)) = doc.split_once(';') {
                let mut ranges = vec![0..left.len()];
                if !doc[left.len() + 1..].trim().is_empty() {
                    ranges.push(left.len() + 1..doc.len());
                }
                ranges
            } else {
                vec![0..doc.len()]
            })
        })
    }

    fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
        Some(NativeQueryDatabase {
            connection_id: "review-fixture".into(),
            database: "main".into(),
        })
    }

    fn begin_owned_native_query(
        &mut self,
        tab: u32,
        _: u32,
        sql: String,
        target: NativeQueryDatabase,
        attachment: Option<Attachment>,
        script: bool,
    ) -> bool {
        assert!(!script);
        self.calls
            .borrow_mut()
            .push((tab, sql, target, attachment.expect("exact attachment")));
        true
    }
}

impl datazen_ui_api::ports::TablePort for Spy {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("unexpected read")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("unexpected write")
    }
}

impl DesktopAdapter for Spy {}

fn fixture() -> (AppState, Calls, Rc<Cell<u32>>, Rc<Cell<bool>>, u32) {
    fixture_with_largest_policy(None)
}

fn fixture_with_largest_policy(
    policy: Option<Rc<Cell<(bool, bool)>>>,
) -> (AppState, Calls, Rc<Cell<u32>>, Rc<Cell<bool>>, u32) {
    let mut state = AppState::default();
    let calls = Calls::default();
    let generation = Rc::new(Cell::new(4));
    let valid = Rc::new(Cell::new(true));
    state.desktop = Box::new(Spy {
        calls: calls.clone(),
        generation: generation.clone(),
        valid_parser: valid.clone(),
        largest_witness_knobs: policy,
    });
    state.connection.desktop_connection = Some("review-fixture".into());
    state.active = Section::Workspace;
    let tab = state.open_query_tab("Review fixture").unwrap();
    state.query.active_editor.sql = SqlEditor::from_doc(UNSAFE);
    (state, calls, generation, valid, tab)
}

fn token(s: &AppState) -> Rc<()> {
    s.query.query_editor_tabs
        .execution_review
        .pending
        .current()
        .unwrap()
        .0
        .clone()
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
fn confirmation_refuses_identical_text_at_a_new_slot_or_document_revision() {
    let (mut s, calls, _, _, tab) = fixture();
    let mut tx = Tx::default();
    let doc = format!("{UNSAFE}; {UNSAFE}");
    let second = UNSAFE.len() + 2;
    s.query.active_editor.sql = SqlEditor::from_doc(doc.as_str());

    s.query.active_editor.sql.set_main_selection(0, UNSAFE.len());
    s.run_query_from(&mut tx, Opener::Editor);
    let old_slot = token(&s);
    s.query.active_editor.sql.set_main_selection(second, doc.len());
    assert_eq!(s.query.active_editor.sql.selected_text(), UNSAFE);
    s.finish_query_review(&mut tx, &old_slot, true);
    assert!(
        calls.borrow().is_empty(),
        "identical bytes at a different slot cannot be approved"
    );

    s.run_query_from(&mut tx, Opener::Editor);
    let old_revision = token(&s);
    s.query.active_editor.sql.replace_range(doc.len(), doc.len(), " ");
    s.query.active_editor.sql.replace_range(doc.len(), doc.len() + 1, "");
    s.query.active_editor.sql.set_main_selection(second, doc.len());
    assert_eq!(s.query.active_editor.sql.doc(), doc);
    assert_eq!(s.query.active_editor.sql.selected_text(), UNSAFE);
    s.finish_query_review(&mut tx, &old_revision, true);
    assert!(
        calls.borrow().is_empty(),
        "restoring exact bytes cannot revive a stale review"
    );

    s.run_query_from(&mut tx, Opener::Editor);
    let fresh = token(&s);
    s.finish_query_review(&mut tx, &fresh, true);
    s.finish_query_review(&mut tx, &fresh, true);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1, "fresh matching review approves once");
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
    s.query.active_editor.sql = SqlEditor::from_doc(format!("{lead}{UNSAFE}"));
    s.query.active_editor.sql
        .set_main_selection(lead.len(), lead.len() + UNSAFE.len());
    s.run_query_from(&mut tx, Opener::Editor);
    let review = token(&s);
    assert!(calls.borrow().is_empty());
    assert_eq!(
        s.query.query_editor_tabs
            .execution_review
            .pending
            .current()
            .unwrap()
            .1
            .sql,
        UNSAFE
    );
    s.finish_query_review(&mut tx, &review, true);
    assert_eq!(calls.borrow().as_slice()[0].1, UNSAFE);
}

#[test]
fn sqlite_transaction_head_is_not_a_substring_or_trigger_body() {
    for input in [
        "BEGIN",
        "begin immediate transaction",
        "COMMIT /* ok */",
        "END TRANSACTION",
        "ROLLBACK TO SAVEPOINT [列表]",
        "SAVEPOINT \"named savepoint\"",
        "RELEASE SAVEPOINT 'name'",
        "\u{feff} /* lead */ -- covered\n\tBEGIN EXCLUSIVE",
    ] {
        assert!(sqlite_transaction_control(input), "{input}");
    }
    for input in [
        "",
        "-- BEGIN",
        "/* BEGIN",
        "'BEGIN'",
        "\"BEGIN\"",
        "[BEGIN]",
        "BEGINNER",
        "BEGIN$foo",
        "BEGINé",
        "ROLLBACK_point",
        "# not SQLite trivia\nBEGIN",
        "SELECT 'BEGIN' /* END */",
        "SELECT [COMMIT] FROM log",
        "CREATE TEMP TRIGGER t AFTER INSERT ON x BEGIN SELECT 1; END",
        "EXPLAIN BEGIN",
        "START TRANSACTION",
        "WITH a AS (SELECT 'ROLLBACK') SELECT * FROM a",
    ] {
        assert!(!sqlite_transaction_control(input), "{input}");
    }
}

#[test]
fn attached_exact_current_and_selection_refuse_without_review_or_dispatch() {
    let (mut s, calls, _, valid_parser, _) = fixture();
    let mut tx = Tx::default();
    let generation = s.query.query_generation;
    for sql in [
        "/* leading comment */ BEGIN",
        "COMMIT",
        "END",
        "ROLLBACK TO current",
        "SAVEPOINT \"quoted name\"",
        "RELEASE current",
    ] {
        s.query.active_editor.sql = SqlEditor::from_doc(sql);
        s.run_query_from(&mut tx, Opener::Toolbar);
        assert_eq!(s.query.active_editor.results.notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
        assert_eq!(s.query.query_generation, generation);
        assert!(!s.query_review_pending());
        assert!(calls.borrow().is_empty());
    }

    let lead = "SELECT 1; ";
    let selected = "BEGIN IMMEDIATE";
    s.query.active_editor.sql = SqlEditor::from_doc(format!("{lead}{selected}"));
    s.query.active_editor.sql
        .set_main_selection(lead.len(), lead.len() + selected.len());
    s.run_query_from(&mut tx, Opener::Editor);
    assert_eq!(s.query.active_editor.results.notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
    assert_eq!(s.query.query_generation, generation);
    assert!(!s.query_review_pending());
    assert!(calls.borrow().is_empty());

    valid_parser.set(false);
    s.query.active_editor.sql = SqlEditor::from_doc(selected);
    s.run_query();
    assert_ne!(s.query.active_editor.results.notice.as_deref(), Some(SQLITE_TRANSACTION_NOTICE));
    assert_eq!(s.query.query_generation, generation);
    assert!(calls.borrow().is_empty());
}

#[test]
fn copy_uses_only_the_live_frozen_selection_and_never_dispatches() {
    let (mut s, calls, attachment, _, _) = fixture();
    let mut tx = Tx::default();
    let lead = "SELECT 1; ";
    s.query.active_editor.sql = SqlEditor::from_doc(format!("{lead}{UNSAFE}"));
    s.query.active_editor.sql
        .set_main_selection(lead.len(), lead.len() + UNSAFE.len());
    s.run_query_from(&mut tx, Opener::Editor);
    let first = token(&s);
    let display = &s
        .query.query_editor_tabs
        .execution_review
        .pending
        .current()
        .unwrap()
        .1
        .display;
    assert!(display.high_risk);
    assert_eq!(
        display.findings.as_slice(),
        ["query.editor.executionConfirm.findingUpdateNoWhere"]
    );
    let mut copied = Vec::new();
    s.with_query_review_sql(&first, |sql| copied.push(sql.to_owned()));
    assert_eq!(copied.as_slice(), [UNSAFE]);
    assert!(s.query_review_pending());
    s.finish_query_review(&mut tx, &first, false);
    s.run_query_from(&mut tx, Opener::Editor);
    let second = token(&s);
    s.with_query_review_sql(&first, |_| panic!("old dialog token copied"));
    attachment.set(5);
    s.with_query_review_sql(&second, |_| panic!("old SQL attachment copied"));
    assert!(calls.borrow().is_empty());
}

#[test]
fn sqlite_select_with_transaction_words_still_dispatches_exactly_to_spy() {
    let (mut s, calls, _, _, _) = fixture();
    let sql = "/* COMMIT */ SELECT 'BEGIN', 'ROLLBACK'";
    s.query.active_editor.sql = SqlEditor::from_doc(sql);
    s.run_query();
    assert!(!s.query_review_pending());
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, sql);
}

#[test]
fn review_freezes_and_copies_only_the_terminator_inside_the_resolved_target() {
    for explicit_include in [None, Some(true), Some(false)] {
        let (mut s, calls, _, _, _) = fixture();
        let mut tx = Tx::default();
        let doc = format!("{UNSAFE} ;");
        s.query.active_editor.sql = SqlEditor::from_doc(doc.as_str());
        if let Some(include) = explicit_include {
            s.query.active_editor.sql
                .set_main_selection(0, if include { doc.len() } else { UNSAFE.len() });
        } else {
            s.query.active_editor.sql.set_main_selection(doc.len(), doc.len());
        }

        s.run_query_from(&mut tx, Opener::Toolbar);
        let review = token(&s);
        let expected = if explicit_include == Some(false) {
            UNSAFE
        } else {
            doc.as_str()
        };
        let pending = &s
            .query.query_editor_tabs
            .execution_review
            .pending
            .current()
            .unwrap()
            .1;
        assert_eq!(pending.sql, expected);
        s.with_query_review_sql(&review, |captured| assert_eq!(captured, expected));
        s.query.active_editor.sql.replace_range(doc.len() - 1, doc.len(), "");
        s.with_query_review_sql(&review, |_| panic!("stale bytes copied"));
        assert!(s.retire_stale_query_review(&mut tx));
        assert!(calls.borrow().is_empty());
    }
}

#[test]
fn approved_resolved_terminator_payload_reaches_only_the_spy_once() {
    for explicit_include in [None, Some(true), Some(false)] {
        let (mut s, calls, _, _, tab) = fixture();
        let mut tx = Tx::default();
        let doc = format!("{UNSAFE} ;");
        let expected = if explicit_include == Some(false) {
            UNSAFE
        } else {
            doc.as_str()
        };
        s.query.active_editor.sql = SqlEditor::from_doc(doc.as_str());
        if let Some(include) = explicit_include {
            s.query.active_editor.sql
                .set_main_selection(0, if include { doc.len() } else { UNSAFE.len() });
        } else {
            s.query.active_editor.sql.set_main_selection(doc.len(), doc.len());
        }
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
        assert!(calls.borrow().is_empty());
        s.finish_query_review(&mut tx, &approved, true);
        s.finish_query_review(&mut tx, &approved, true);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, tab);
        assert_eq!(calls[0].1, expected);
        assert_eq!(calls[0].2.database, "main");
        assert_eq!(calls[0].3.generation, 4);
    }
}

#[test]
fn projection_uses_authoritative_outer_boundary_not_inner_semicolons() {
    let raw = "UPDATE things SET text = 'inner;value' /* comment; */";
    let doc = format!("{raw};  ");
    let mut editor = SqlEditor::from_doc(doc.as_str());
    editor.set_main_selection(doc.len(), doc.len());
    let authoritative = |_: &str| Ok(vec![0..raw.len()]);
    assert_eq!(
        editor.review_execution_text(authoritative).unwrap(),
        Some(format!("{raw};"))
    );
    assert_eq!(
        editor
            .query_execution_text(|source| Some(authoritative(source)))
            .unwrap(),
        Some(raw.to_owned())
    );
    editor.set_main_selection(0, raw.len());
    assert_eq!(
        editor.review_execution_text(authoritative).unwrap(),
        Some(raw.to_owned())
    );
    assert!(editor
        .review_execution_text(|_| Err("no authoritative frame".into()))
        .is_err());
}

#[test]
fn editing_replacement_reconnect_and_missing_parser_do_not_issue() {
    let (mut s, calls, attachment, valid, _) = fixture();
    let mut tx = Tx::default();
    s.run_query();
    let stale = token(&s);
    s.query.active_editor.sql.replace_range(0, UNSAFE.len(), OTHER);
    s.query.active_editor.sql.replace_range(0, OTHER.len(), UNSAFE);
    s.finish_query_review(&mut tx, &stale, true);

    s.run_query();
    let stale = token(&s);
    s.query.active_editor.sql = SqlEditor::from_doc(UNSAFE);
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
#[test]
fn generic_owned_issue_does_not_arm_reviewed_read_only_modal() {
    let (mut s, calls, _, _, tab) = fixture();
    let owner = s.query_ask_owner().unwrap();
    s.issue_prepared_query(tab, "SELECT 1".into(), Some(owner), None);
    assert_eq!(calls.borrow().len(), 1);
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .is_none());
}

#[test]
fn typed_read_only_page_is_bound_to_the_live_native_run_even_after_terminal() {
    let policy = Rc::new(Cell::new((false, false)));
    let (mut s, calls, _, _, tab) = fixture_with_largest_policy(Some(policy));
    s.query.active_editor.sql = SqlEditor::from_doc("SELECT 1");
    s.run_query();
    assert_eq!(calls.borrow().len(), 1);
    let generation = s.query.query_generation;
    let AskOwner { target, attachment } = s.query_ask_owner().unwrap();
    let reason = || NativeQueryBlockReason::ReadOnly {
        editor_tab: tab,
        target: target.clone(),
        attachment: attachment.clone(),
    };
    s.deliver_host_job(datazen_ui_api::AdapterDelivery::QueryTerminal { generation });
    assert!(
        s.query.native_query.is_some(),
        "terminal receipt precedes the result page"
    );
    s.stage_query_read_only_receipt(generation.wrapping_sub(1), Some(reason()));
    assert!(
        !s.query.query_editor_tabs
            .execution_review
            .read_only_flight
            .as_ref()
            .unwrap()
            .delivered
    );
    s.deliver_host_job(datazen_ui_api::AdapterDelivery::QueryPage {
        generation,
        page: Err("the statement failed: SqlError".into()),
        execution_stats: None,
        artifact: None,
        published: None,
        native_block_reason: Some(reason()),
    });
    assert!(s.query.query_loading.is_none());
    assert!(s.query.native_query.is_none());
    let flight = s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .as_ref()
        .unwrap();
    assert!(flight.delivered && flight.notice.lease.owns(&s));
    assert_eq!(flight.notice.text_key(), READ_ONLY_NOTICE_TEXT);
    assert!(s
        .query.active_editor.results
        .tabs
        .iter()
        .any(|row| row.generation == Some(generation)
            && row.error_key == Some("query.nativeStatementRejected")));

    assert!(!s.settle_query_read_only_notice(&mut Tx::default()));
    s.stage_query_read_only_receipt(generation, Some(reason()));
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .is_none());
    assert!(!s.query_safety_notice_active());
}

#[test]
fn foreign_read_only_receipt_and_same_tab_route_reentry_fail_closed() {
    let policy = Rc::new(Cell::new((false, false)));
    let (mut s, _, _, _, tab) = fixture_with_largest_policy(Some(policy.clone()));
    s.query.active_editor.sql = SqlEditor::from_doc("SELECT 1");
    s.run_query();
    let generation = s.query.query_generation;
    let AskOwner {
        target,
        mut attachment,
    } = s.query_ask_owner().unwrap();
    attachment.generation += 1;
    s.stage_query_read_only_receipt(
        generation,
        Some(NativeQueryBlockReason::ReadOnly {
            editor_tab: tab,
            target,
            attachment,
        }),
    );
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .is_none());

    let (mut s, _, _, _, _) = fixture_with_largest_policy(Some(policy));
    s.query.active_editor.sql = SqlEditor::from_doc("SELECT 1");
    s.run_query();
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .is_some());
    s.select(crate::types::Section::Connections);
    s.select(crate::types::Section::Workspace);
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .read_only_flight
        .is_none());
}

#[test]
fn exact_safe_mode_refusal_only_arms_one_owner_bound_informational_notice() {
    assert!(
        evaluate(UNSAFE, Some(true), Some(false))
            .1
            .proven_safe_mode_block
    );
    assert!(!evaluate(UNSAFE, None, Some(false)).1.proven_safe_mode_block);
    assert!(
        !evaluate("invalid sql", Some(true), Some(false))
            .1
            .proven_safe_mode_block
    );
    assert!(
        !evaluate("SELECT 1; SELECT 2", Some(true), Some(false))
            .1
            .proven_safe_mode_block
    );

    let policy = Rc::new(Cell::new((true, false)));
    let (mut s, calls, attachment, _, _) = fixture_with_largest_policy(Some(policy));
    let mut tx = Tx::default();
    let generation = s.query.query_generation;
    let original = s.query.active_editor.sql.doc().to_owned();
    s.run_query_from(&mut tx, Opener::Toolbar);
    assert!(s.query_safety_notice_active());
    assert!(!s.query_review_pending());
    assert!(s.query.active_editor.results.notice.is_none());
    let current = |s: &AppState| {
        s.query.query_editor_tabs
            .execution_review
            .safe_notice
            .current()
            .unwrap()
            .0
            .clone()
    };
    let first = current(&s);
    s.run_query_from(&mut tx, Opener::Toolbar);
    assert!(Rc::ptr_eq(&first, &current(&s)));
    s.dismiss_safe_notice(&mut tx, &first);
    assert!(!s.query_safety_notice_active());

    s.run_query_from(&mut tx, Opener::Editor);
    let second = current(&s);
    s.dismiss_safe_notice(&mut tx, &first);
    assert!(Rc::ptr_eq(&second, &current(&s)));
    attachment.set(5);
    assert!(!s.query_safety_notice_active());
    assert!(s.retire_stale_query_review(&mut tx));
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .safe_notice
        .current()
        .is_none());
    assert!(calls.borrow().is_empty());
    assert_eq!(s.query.query_generation, generation);
    assert_eq!(s.query.active_editor.sql.doc(), original);
}

#[test]
fn stale_review_token_cannot_copy_or_consume_a_new_confirmation() {
    let (mut s, calls, _, _, _) = fixture();
    let mut tx = Tx::default();
    s.run_query_from(&mut tx, Opener::Toolbar);
    let first = token(&s);
    s.finish_query_review(&mut tx, &first, false);
    s.run_query_from(&mut tx, Opener::Toolbar);
    let current = token(&s);
    assert!(!Rc::ptr_eq(&first, &current));
    s.copy_query_review(&mut tx, &first);
    s.finish_query_review(&mut tx, &first, true);
    let (active, review) = s
        .query.query_editor_tabs
        .execution_review
        .pending
        .current()
        .unwrap();
    assert!(Rc::ptr_eq(active, &current));
    assert!(review.copied_until.is_none());
    assert!(calls.borrow().is_empty());
    s.copy_query_review(&mut tx, &current);
    assert!(s
        .query.query_editor_tabs
        .execution_review
        .pending
        .current()
        .unwrap()
        .1
        .copied_until
        .is_some());
    s.finish_query_review(&mut tx, &current, false);
    assert!(!s.query_review_pending());
    assert!(calls.borrow().is_empty());
}

#[test]
fn only_the_exact_registered_engine_uses_the_extra_review() {
    assert!(statement_review("sqlite").is_some());
    for other in [
        "",
        "sqlite3",
        "SQLITE",
        "sqlite ",
        "rqlite",
        "turso",
        "postgresql",
        "unknown",
    ] {
        assert!(statement_review(other).is_none(), "{other}");
    }
}
