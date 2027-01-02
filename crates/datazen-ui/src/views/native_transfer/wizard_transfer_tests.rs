use super::*;
use datazen_ui_api::{
    native_database_transfer::{Reviewed, Statement, StatementKind, WritePreview},
    native_migration_profiles::TransferWriteMode,
    native_transfer::{
        NativeSqlFileCompression, NativeSqlFileDestination, NativeSqlFileEncoding,
        NativeSqlFileMode, NativeSqlFileReview,
    },
};

fn transfer(step: MigrationStep) -> AppState {
    state(Transfer, step)
}

fn sql_file(step: MigrationStep) -> AppState {
    let mut s = transfer(step);
    let file = &mut s.tools.native_transfer.sql_file;
    file.active = true;
    file.destination = Some(NativeSqlFileDestination {
        token: "tok".into(),
        display_name: "target.sql".into(),
    });
    file.encoding = NativeSqlFileEncoding::Utf16Le;
    file.compression = NativeSqlFileCompression::Gzip;
    s
}

fn reviewed(destructive: bool) -> AppState {
    let mut s = transfer(Preview);
    let review = Reviewed {
        token: "review".into(),
        generated_scope: "scope".into(),
        destructive,
        warnings: vec!["w1".into()],
        statements: vec![
            Statement {
                source: "t1".into(),
                target: "t1".into(),
                kind: StatementKind::CreateTable,
                sql: "CREATE TABLE t1(id INTEGER)".into(),
            },
            Statement {
                source: "t1".into(),
                target: "t1".into(),
                kind: StatementKind::CreateIndex,
                sql: "CREATE INDEX i1 ON t1(id)".into(),
            },
        ],
        tables: vec![WritePreview {
            source: "t1".into(),
            target: "t1".into(),
            mapped_columns: 1,
            estimated_rows: Some(10),
            source_filter: None,
            recordset: None,
        }],
    };
    if destructive {
        let options = &mut s.tools.native_transfer.profiles.transfer_options;
        options.write_mode = TransferWriteMode::DropCreateInsert;
        options.confirmed_destructive = true;
    }
    let form = &mut s.tools.native_transfer.database_transfer;
    form.ddl.seed(&review);
    form.review = Some(review);
    s
}

#[test]
fn transfer_chrome_and_step_rail_lay_out_at_both_sizes() {
    for size in [MINIMUM, DESIGN] {
        let rt = mount(transfer(Endpoints), size, true);
        let root = node(&rt, "native-data-transfer-window");
        assert_eq!(root.rect, [0.0, 0.0, size.0, size.1]);
        node(&rt, "data-transfer-window-chrome");
        assert_eq!(
            node(&rt, "data-transfer-window-title").text.as_deref(),
            Some(t("common.dataTransfer"))
        );
        for step in [
            "endpoints",
            "setup",
            "objects",
            "mapping",
            "preview",
            "result",
        ] {
            node(&rt, &format!("data-transfer-step-{step}"));
        }
        let rail = node(&rt, "data-transfer-progress-band").rect;
        let body = node(&rt, "migration-wizard-scroll").rect;
        assert!(
            rail[1] + rail[3] <= body[1] + 0.5,
            "rail {rail:?} above body {body:?}"
        );
        assert_eq!(node(&rt, "data-transfer-status-bar").rect[3], 40.0);
        assert!(rt.state.tools.native_transfer.step == Endpoints);
        assert!(!node(&rt, "data-transfer-back").focusable);
        assert!(node(&rt, "data-transfer-next").focusable);
        assert!(!has(&rt, "data-transfer-execute"));
        assert!(!has(&rt, "data-transfer-cancel"));
    }
}

#[test]
fn endpoints_render_the_profile_row_and_destination_controls() {
    let rt = mount(transfer(Endpoints), DESIGN, true);
    for key in [
        "data-transfer-profile-controls",
        "data-transfer-profile-name",
        "data-transfer-profile-save",
        "data-transfer-profile-load",
        "data-transfer-profile-select-trigger",
        "data-transfer-destination-database",
        "data-transfer-destination-sql-file",
        "data-transfer-source",
        "data-transfer-target",
    ] {
        node(&rt, key);
    }
    assert!(!has(&rt, "data-transfer-sql-file-endpoints"));
}

#[test]
fn sql_file_destination_keeps_source_and_replaces_the_target_column() {
    for encoding in [
        NativeSqlFileEncoding::Utf16Le,
        NativeSqlFileEncoding::Utf8Bom,
    ] {
        let mut s = sql_file(Endpoints);
        s.tools.native_transfer.sql_file.encoding = encoding;
        let rt = mount(s, DESIGN, true);
        for key in [
            "data-transfer-sql-file-endpoints",
            "data-transfer-source-connection-field-trigger",
            "data-transfer-source-database-field-trigger",
            "data-transfer-sql-file-dialect-trigger",
            "data-transfer-sql-file-encoding-trigger",
            "data-transfer-sql-file-compression-trigger",
            "data-transfer-sql-file-target-database",
            "data-transfer-sql-file-target-schema",
        ] {
            node(&rt, key);
        }
        assert_eq!(
            node(&rt, "data-transfer-sql-file-destination-name")
                .text
                .as_deref(),
            Some("target.sql")
        );
        assert!(has_text(&rt, t("transfer.destination.targetScopeHint")));
        assert!(!has(&rt, "data-transfer-target"));
    }
}

#[test]
fn setup_shows_the_mode_group_and_non_destructive_options() {
    let rt = mount(transfer(Setup), DESIGN, true);
    node(&rt, "data-transfer-setup");
    for key in [
        "data-transfer-mode-data",
        "data-transfer-mode-structure",
        "data-transfer-mode-both",
        "data-transfer-write-mode-trigger",
        "data-transfer-batch-size",
        "data-transfer-stop-on-error",
    ] {
        node(&rt, key);
    }
    assert!(has_text(&rt, t("transfer.resumeCapabilityHint")));
    assert!(!has(&rt, "data-transfer-use-target-default-collation"));
    assert!(!has(&rt, "data-transfer-destructive-confirm"));
    assert!(!has(&rt, "data-transfer-batch-size-error"));
    assert!(node(&rt, "data-transfer-next").focusable);
}

#[test]
fn destructive_setup_requires_confirmation_then_rechecks_batch_size() {
    for mode in [
        TransferWriteMode::TruncateInsert,
        TransferWriteMode::DropCreateInsert,
    ] {
        let mut s = transfer(Setup);
        s.tools.native_transfer.profiles.transfer_options.write_mode = mode;
        let rt = mount(s, DESIGN, true);
        node(&rt, "data-transfer-destructive-confirm");
        assert_eq!(
            has(&rt, "data-transfer-use-target-default-collation"),
            mode == TransferWriteMode::DropCreateInsert
        );
        assert!(!node(&rt, "data-transfer-next").focusable);
        let mut s = transfer(Setup);
        s.tools.native_transfer.profiles.transfer_options.write_mode = mode;
        s.tools.native_transfer
            .profiles
            .transfer_options
            .confirmed_destructive = true;
        let rt = mount(s, DESIGN, true);
        assert!(node(&rt, "data-transfer-next").focusable);
    }
    let mut s = transfer(Setup);
    s.tools.native_transfer.sql_file.batch_size.text = "501".into();
    let rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-batch-size-error");
    assert!(!node(&rt, "data-transfer-next").focusable);
}

#[test]
fn structure_and_data_mode_displays_the_collation_option() {
    let mut s = transfer(Setup);
    s.tools.native_transfer.profiles.transfer_options.mode = NativeSqlFileMode::StructureAndData;
    let rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-mode-both");
    node(&rt, "data-transfer-use-target-default-collation");
    assert!(!has(&rt, "data-transfer-destructive-confirm"));
}

#[test]
fn object_step_gates_empty_selection_and_shows_target_and_status_for_real_rows() {
    let mut s = transfer(Objects);
    s.tools.native_transfer
        .source
        .catalog
        .as_mut()
        .unwrap()
        .tables
        .clear();
    let rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-objects-empty");
    node(&rt, "data-transfer-reinspect");
    assert!(!node(&rt, "data-transfer-next").focusable);

    let rt = mount(transfer(Objects), DESIGN, true);
    node(&rt, "data-transfer-table-row-0");
    node(&rt, "data-transfer-table-row-1");
    assert!(has_text(&rt, "t1"));
    assert!(has_text(&rt, "→ t1"));
    assert!(has_text(&rt, t("sync.mappingMatched")));
    assert!(node(&rt, "data-transfer-next").focusable);
    assert!(!has(&rt, "data-transfer-objects-empty"));
}

#[test]
fn object_list_modes_keep_geometry_and_distinct_selection_owners() {
    for size in [MINIMUM, DESIGN] {
        for dark in [false, true] {
            let mut db = mount(transfer(Objects), size, dark);
            let mut file = mount(sql_file(Objects), size, dark);
            for index in 0..2 {
                let key = format!("data-transfer-table-row-{index}");
                let row_db = node(&db, &key).rect;
                let row_file = node(&file, &key).rect;
                assert!(row_db[3] >= 36.0 && row_file[3] >= 36.0);
                assert_eq!(row_db[0], row_file[0]);
                assert_eq!(row_db[2], row_file[2]);
                assert_eq!(
                    node(&db, &format!("data-transfer-table-check-{index}")).label,
                    node(&file, &format!("data-transfer-table-check-{index}")).label
                );
            }
            let enabled = |state: &AppState, name: &str| {
                let draft = &state.tools.native_transfer;
                draft.database_transfer.enabled(
                    name,
                    draft.target.catalog.as_ref().unwrap(),
                    draft.profiles.transfer_options.mode,
                )
            };
            assert!(enabled(&db.state, "t1") && enabled(&db.state, "t2"));
            click(&mut db, "data-transfer-table-check-0");
            assert!(!enabled(&db.state, "t1") && enabled(&db.state, "t2"));
            assert!(db.state.tools.native_transfer.sql_file.table_selected("t1"));
            click(&mut db, "data-transfer-deselect-all");
            assert!(!enabled(&db.state, "t1") && !enabled(&db.state, "t2"));
            assert!(!node(&db, "data-transfer-next").focusable);
            click(&mut db, "data-transfer-select-all");
            assert!(enabled(&db.state, "t1") && enabled(&db.state, "t2"));
            assert!(node(&db, "data-transfer-next").focusable);

            assert!(file.state.tools.native_transfer.sql_file.table_selected("t1"));
            click(&mut file, "data-transfer-table-check-0");
            let draft = &file.state.tools.native_transfer;
            assert!(!draft.sql_file.table_selected("t1"));
            assert!(draft.sql_file.table_selected("t2"));
            assert!(enabled(&file.state, "t1"));
            assert!(node(&file, "data-transfer-next").focusable);
            click(&mut file, "data-transfer-table-check-1");
            assert!(!node(&file, "data-transfer-next").focusable);
            click(&mut file, "data-transfer-table-check-0");
            assert!(node(&file, "data-transfer-next").focusable);
        }
    }
}

#[test]
fn a_long_object_list_fits_the_narrow_design_without_horizontal_overflow() {
    let mut s = transfer(Objects);
    s.tools.native_transfer.source.catalog.as_mut().unwrap().tables =
        (0..40).map(|i| format!("t{i}")).collect();
    let rt = mount(s, MINIMUM, true);
    let body = node(&rt, "migration-wizard-content").rect;
    assert!(
        body[0] >= -0.5 && body[0] + body[2] <= MINIMUM.0 + 0.5,
        "body {body:?}"
    );
    node(&rt, "data-transfer-table-row-39");
    assert!(has_text(&rt, "t39"));
}

#[test]
fn mapping_rail_preserves_file_and_database_focus_and_width() {
    let rail = "data-transfer-mapping-sidebar";
    let first = "data-transfer-mapping-table-item-t1";
    let second = "data-transfer-mapping-table-item-t2";
    for size in [MINIMUM, DESIGN] {
        for dark in [false, true] {
            let mut db = transfer(Mapping);
            db.tools.native_transfer.database_transfer.active = Some("t1".into());
            db.tools.native_transfer.database_transfer.editor.table.create_new = false;
            let db = mount(db, size, dark);
            let file = mount(sql_file(Mapping), size, dark);
            let width = node(&db, rail).rect[2];
            assert_eq!(width, node(&file, rail).rect[2]);
            assert!(width == 120.0 || width == 224.0);
            assert!(node(&db, first).focusable);
            assert!(!node(&file, first).focusable);
            assert!(node(&db, second).focusable && node(&file, second).focusable);
            for rt in [&db, &file] {
                let active = node(rt, first);
                let other = node(rt, second);
                assert!(active.rect[1] < other.rect[1]);
                assert_eq!(active.rect[2], other.rect[2]);
                assert!(active.fill != other.fill);
                assert_eq!(other.label.as_deref(), Some("t2"));
            }
        }
    }
}

#[test]
fn mapping_step_uses_the_same_gate_for_the_notice_and_next_action() {
    for read_only in [false, true] {
        let mut s = transfer(Mapping);
        s.tools.native_transfer.database_transfer.active = Some("t1".into());
        s.tools.native_transfer.target.catalog.as_mut().unwrap().read_only = read_only;
        let rt = mount(s, DESIGN, true);
        node(&rt, "data-transfer-mapping-step");
        node(&rt, "data-transfer-mapping-editor-t1");
        assert_eq!(has(&rt, "data-transfer-mapping-gate"), read_only);
        assert_eq!(node(&rt, "data-transfer-next").focusable, !read_only);
    }
}

#[test]
fn failed_preview_shows_retry_and_returns_to_mapping_without_executing() {
    let mut s = sql_file(Preview);
    s.tools.native_transfer.sql_file.error = Some("backend refused".into());
    let mut rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-preview-error");
    node(&rt, "data-transfer-preview-error-message");
    node(&rt, "data-transfer-preview-retry");
    assert!(!node(&rt, "data-transfer-execute").focusable);
    assert!(!has(&rt, "data-transfer-next"));
    assert!(!has(&rt, "data-transfer-ddl-preview-0"));
    click(&mut rt, "data-transfer-preview-back-mapping");
    assert!(rt.state.tools.native_transfer.step == Mapping);
}

#[test]
fn preview_includes_the_editable_table_ddl_index_copy_plan_and_warning() {
    let rt = mount(reviewed(false), DESIGN, true);
    for key in [
        "data-transfer-preview",
        "data-transfer-ddl-editor-t1",
        "data-transfer-copy-ddl-t1",
        "data-transfer-copy-ddl-t1-index",
        "data-transfer-ddl-preview-t1-index-1",
        "data-transfer-cancel",
    ] {
        node(&rt, key);
    }
    assert!(has_text(&rt, "t1 → t1 (insert)"));
    assert!(has_text(&rt, "w1"));
    assert!(node(&rt, "data-transfer-execute").focusable);
    assert!(!has(&rt, "data-transfer-next"));
    assert!(!has_text(&rt, t("transfer.executing")));
}

#[test]
fn destructive_statements_stay_in_the_confirmed_write_plan() {
    let mut s = reviewed(true);
    s.tools.native_transfer
        .database_transfer
        .review
        .as_mut()
        .unwrap()
        .statements
        .push(Statement {
            source: "t1".into(),
            target: "t1".into(),
            kind: StatementKind::DropTable,
            sql: "DROP TABLE t1".into(),
        });
    let mut rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-copy-ddl-t1");
    assert!(!has(&rt, "data-transfer-copy-ddl-t1-dropTable"));
    assert!(!has(&rt, "data-transfer-ddl-editor-t1-dropTable"));
    assert!(!has(&rt, "data-transfer-execute-confirm-dialog"));
    click(&mut rt, "data-transfer-execute");
    node(&rt, "data-transfer-execute-confirm-dialog");
    node(&rt, "data-transfer-execute-confirm");
    node(&rt, "data-transfer-execute-confirm-table-t1");
    click(&mut rt, "data-transfer-execute-confirm-cancel");
    assert!(!has(&rt, "data-transfer-execute-confirm-dialog"));
    assert!(!rt.state.tools.native_transfer.database_transfer.running);
}

#[test]
fn sql_file_ddl_is_plain_and_execution_disables_resubmission() {
    let mut s = sql_file(Preview);
    s.tools.native_transfer.sql_file.review = Some(NativeSqlFileReview {
        fingerprint: "review".into(),
        statements: vec!["CREATE TABLE t1(id INTEGER)".into()],
        estimated_rows: Some(10),
        tables: vec![],
    });
    s.tools.native_transfer.sql_file.running = true;
    let rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-ddl-preview-0");
    node(&rt, "data-transfer-copy-ddl-0");
    assert!(has_text(&rt, "CREATE TABLE t1(id INTEGER)"));
    assert!(!has(&rt, "data-transfer-ddl-editor-t1"));
    assert!(!node(&rt, "data-transfer-execute").focusable);
    assert!(node(&rt, "data-transfer-cancel").focusable);
    let mut s = sql_file(Result);
    s.tools.native_transfer.sql_file.running = true;
    let rt = mount(s, DESIGN, true);
    assert!(has_text(&rt, t("transfer.executing")));
    assert!(!node(&rt, "data-transfer-next").focusable);
}

#[test]
fn pending_reconciliation_blocks_re_review_and_backward_navigation() {
    for blocked in [true, false] {
        let mut s = transfer(Result);
        s.tools.native_transfer.database_transfer.reconciliation_required = blocked;
        let rt = mount(s, DESIGN, true);
        node(&rt, "data-transfer-result");
        assert_eq!(node(&rt, "data-transfer-next").focusable, !blocked);
        assert_eq!(node(&rt, "data-transfer-back").focusable, !blocked);
        assert!(!has(&rt, "data-transfer-execute"));
    }
}

#[test]
fn transfer_operation_error_closes_and_returns_to_the_unreviewed_preview() {
    let mut s = transfer(Preview);
    s.tools.native_transfer.database_transfer.operation_error_open = true;
    s.tools.native_transfer.database_transfer.error = Some("boom".into());
    let mut rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-error-dialog-title");
    node(&rt, "data-transfer-error");
    assert_eq!(
        node(&rt, "data-transfer-error-text").text.as_deref(),
        Some("boom")
    );
    click(&mut rt, "data-transfer-error-ok");
    assert!(!has(&rt, "data-transfer-error-dialog"));
    assert!(!node(&rt, "data-transfer-execute").focusable);
}

#[test]
fn transfer_limitations_are_mounted_only_while_open() {
    let mut s = transfer(Endpoints);
    s.tools.native_transfer.limitations = Some(false);
    let mut rt = mount(s, DESIGN, true);
    node(&rt, "data-transfer-limitations");
    node(&rt, "data-transfer-limitations-dialog");
    click(&mut rt, "data-transfer-limitations-close");
    assert!(!has(&rt, "data-transfer-limitations-dialog"));
    assert!(rt.state.tools.native_transfer.limitations.is_none());
}

#[test]
fn ddl_copy_targets_distinguish_drop_statements_from_table_definitions() {
    use crate::views::native_transfer::wizard_transfer_ddl::statement_card;
    let mut rt = Runtime::new(
        transfer(Preview),
        |s: &AppState, _| {
            let card = |kind, sql: &str, index| {
                statement_card(
                    s,
                    &Statement {
                        source: "a".into(),
                        target: "a".into(),
                        kind,
                        sql: sql.to_owned(),
                    },
                    index,
                    true,
                )
            };
            rune::col()
                .w_full()
                .child(card(
                    StatementKind::CreateTable,
                    "CREATE TABLE a(id INTEGER)",
                    0,
                ))
                .child(card(StatementKind::DropTable, "DROP TABLE a", 1))
        },
        DESIGN,
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    node(&rt, "data-transfer-copy-ddl-a");
    node(&rt, "data-transfer-copy-ddl-a-dropTable");
    node(&rt, "data-transfer-ddl-preview-a-dropTable-1");
    assert!(!has(&rt, "data-transfer-ddl-editor-a-dropTable"));
}

#[test]
fn transfer_across_the_same_physical_identity_cannot_leave_endpoints() {
    let mut s = transfer(Endpoints);
    s.tools.native_transfer.target.catalog.as_mut().unwrap().identity = "source".into();
    let rt = mount(s, MINIMUM, true);
    node(&rt, "data-transfer-source");
    node(&rt, "data-transfer-target");
    assert!(!node(&rt, "data-transfer-next").focusable);
    assert!(!has(&rt, "data-transfer-execute"));
}

#[test]
fn actual_mapping_parent_owns_the_target_draft_and_existing_target_picker() {
    use rune::{Key, KeyEvent};

    let mut s = transfer(Mapping);
    s.tools.native_transfer.profiles.transfer_options.mode = NativeSqlFileMode::StructureAndData;
    s.select_database_mapping("t1");
    let mut rt = mount(s, DESIGN, false);
    assert!(has(&rt, "data-transfer-target-table-trigger"));
    assert!(has(&rt, "data-transfer-create-new"));
    click(&mut rt, "data-transfer-create-new");
    assert!(has(&rt, "data-transfer-new-target-table"));
    assert!(
        rt.state.database_transfer_request().is_err(),
        "empty new table cannot clear mapping gate"
    );
    click(&mut rt, "data-transfer-new-target-table");
    rt.key(KeyEvent::from(Key::Text("t1_copy".into())));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let request = rt
        .state
        .database_transfer_request()
        .expect("actual named target");
    let row = request
        .tables
        .iter()
        .find(|row| row.source_table == "t1")
        .unwrap();
    assert!(row.create_new);
    assert_eq!(row.target_table, "t1_copy");
    rt.key(KeyEvent::from(Key::Tab));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let after_tab = rt.state.database_transfer_request().unwrap();
    assert_eq!(
        after_tab
            .tables
            .iter()
            .find(|row| row.source_table == "t1")
            .unwrap()
            .target_table,
        "t1_copy"
    );
    click(&mut rt, "data-transfer-auto-match");
    let request = rt
        .state
        .database_transfer_request()
        .expect("column edits keep the parent-owned target");
    let row = request
        .tables
        .iter()
        .find(|row| row.source_table == "t1")
        .unwrap();
    assert!(row.create_new);
    assert_eq!(row.target_table, "t1_copy");
    assert_eq!(
        row.columns.as_deref().unwrap(),
        &[("id".to_owned(), "id".to_owned())]
    );
    assert!(
        !request
            .tables
            .iter()
            .find(|row| row.source_table == "t2")
            .unwrap()
            .create_new
    );

    click(&mut rt, "data-transfer-create-new");
    assert!(has(&rt, "data-transfer-target-table-trigger"));
    assert!(
        rt.state.database_transfer_request().is_err(),
        "existing target must be selected"
    );
    click(&mut rt, "data-transfer-target-table-trigger");
    click(&mut rt, "option0");
    let request = rt
        .state
        .database_transfer_request()
        .expect("existing target restored");
    let row = request
        .tables
        .iter()
        .find(|row| row.source_table == "t1")
        .unwrap();
    assert_eq!(row.target_table, "t1");
    assert!(!row.create_new);
    assert!(!has(&rt, "data-transfer-new-target-table"));
}

#[test]
fn actual_mapping_mounts_only_parent_owned_scope_and_keeps_it_during_column_changes() {
    use crate::views::{TransferRecordset, TransferRecordsetBound};
    for (size, dark) in [(MINIMUM, false), (DESIGN, true)] {
        let mut s = transfer(Mapping);
        s.tools.native_transfer.profiles.transfer_options.mode = NativeSqlFileMode::StructureAndData;
        s.select_database_mapping("t1");
        let source = s
            .tools.native_transfer
            .source_selections
            .entry("t1".into())
            .or_default();
        source.set_recordset(
            Some(TransferRecordset {
                order_by: Some("id".into()),
                start: Some(TransferRecordsetBound {
                    value: "100".into(),
                    inclusive: true,
                }),
                limit: Some(250.0),
                ..Default::default()
            }),
            &["id".into()],
        );
        let selection = source.request().unwrap();
        let mut rt = mount(s, size, dark);
        let recordset_key = "data-transfer-recordset";
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|element| !element.exiting && element.key.as_deref() == Some(recordset_key))
                .count(),
            1
        );
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|element| !element.exiting && element.key.as_deref() == Some("kit-root"))
                .count(),
            1
        );
        let editor = node(&rt, "data-transfer-column-editor").rect;
        let scope = node(&rt, "data-transfer-source-scope-t1").rect;
        let recordset = node(&rt, recordset_key).rect;
        assert!(
            editor[1] + editor[3] <= scope[1] + 0.5,
            "source scope follows the column table"
        );
        assert!(recordset[0] >= -0.5 && recordset[0] + recordset[2] <= size.0 + 0.5,
            "recordset must remain horizontally within the wizard even when its vertical content scrolls");
        for old in [
            "data-transfer-target-table-input",
            "data-transfer-create-new-toggle",
            "data-transfer-column-top",
        ] {
            assert!(!has(&rt, old), "no retired duplicate control {old}");
        }
        click(&mut rt, "data-transfer-auto-match");
        let source = &rt.state.tools.native_transfer.source_selections["t1"];
        assert_eq!(source.request().unwrap(), selection);
        assert_eq!(source.range.start_edit.text, "100");
        assert_eq!(source.range.limit_edit.text, "250");
        let request = rt.state.database_transfer_request().unwrap();
        let selected = request
            .tables
            .iter()
            .find(|row| row.source_table == "t1")
            .unwrap();
        assert_eq!(selected.source_selection, selection);
    }
}

#[test]
fn actual_transfer_ddl_editor_types_multiline_and_rereviews_before_any_apply() {
    use datazen_ui_api::native_database_transfer::Request;
    use rune::{Key, KeyEvent};
    let mut s = reviewed(true);
    s.tools.native_transfer.profiles.transfer_options.mode = NativeSqlFileMode::StructureAndData;
    let requests = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let retired = std::rc::Rc::new(std::cell::Cell::new(0));
    s.desktop = Box::new(WindowAdapter {
        recovery_jobs: Some(requests.clone()),
        discarded_confirmations: Some(retired.clone()),
        ..WindowAdapter::default()
    });
    let mut rt = mount(s, DESIGN, false);
    let key = "data-transfer-ddl-editor-t1";
    click(&mut rt, key);
    assert!(
        rt.state
            .tools.native_transfer
            .database_transfer
            .ddl
            .editor("t1")
            .unwrap()
            .focused
    );
    let original = "CREATE TABLE t1(id INTEGER)";
    for (event, expected) in [
        (Key::Home, original.to_owned()),
        (Key::Text("-- draft".into()), format!("-- draft{original}")),
        (Key::Enter, format!("-- draft\n{original}")),
        (Key::Backspace, format!("-- draft{original}")),
        (Key::Enter, format!("-- draft\n{original}")),
    ] {
        rt.key(KeyEvent::from(event));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            rt.state
                .tools.native_transfer
                .database_transfer
                .ddl
                .editor("t1")
                .unwrap()
                .text,
            expected
        );
    }
    let form = &rt.state.tools.native_transfer.database_transfer;
    assert!(form.ddl.dirty);
    assert_eq!(form.ddl.last_edited.as_deref(), Some("t1"));
    assert!(retired.get() >= 4);
    assert!(!form.running && !form.reviewing);
    assert!(requests.borrow().is_empty());
    assert!(has(&rt, "data-transfer-ddl-preview-t1-index-1"));
    assert!(!has(&rt, "data-transfer-ddl-editor-t1-index"));
    click(&mut rt, "data-transfer-execute");
    let jobs = requests.borrow();
    let [AdapterJob::NativeDatabaseTransfer {
        request: Request::Review(plan),
        ..
    }] = jobs.as_slice()
    else {
        panic!("dirty typed DDL must review, not execute")
    };
    let row = plan
        .tables
        .iter()
        .find(|row| row.source_table == "t1")
        .unwrap();
    assert_eq!(
        row.ddl_override.as_deref(),
        Some("-- draft\nCREATE TABLE t1(id INTEGER)")
    );
    assert!(rt.state.tools.native_transfer.database_transfer.reviewing);
    assert!(!rt.state.tools.native_transfer.database_transfer.running);
    assert!(!has(&rt, key));
}

#[test]
fn actual_transfer_editor_accepts_the_generated_review_seed_and_keeps_the_user_draft() {
    use rune::{Key, KeyEvent};
    let mut s = reviewed(true);
    s.tools.native_transfer.profiles.transfer_options.mode = NativeSqlFileMode::StructureAndData;
    let form = &mut s.tools.native_transfer.database_transfer;
    let next = form.review.as_mut().unwrap();
    next.statements[0].sql = "CREATE TABLE t1(id INTEGER, value TEXT)".into();
    form.ddl.seed(next);
    let mut rt = mount(s, DESIGN, true);
    let key = "data-transfer-ddl-editor-t1";
    click(&mut rt, key);
    rt.key(KeyEvent::from(Key::Home));
    rt.key(KeyEvent::from(Key::Text("-- user".into())));
    rt.key(KeyEvent::from(Key::Enter));
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    let draft = "-- user\nCREATE TABLE t1(id INTEGER, value TEXT)";
    let form = &mut rt.state.tools.native_transfer.database_transfer;
    assert_eq!(form.ddl.editor("t1").unwrap().text, draft);
    let next = form.review.as_mut().unwrap();
    next.statements[0].sql = "CREATE TABLE t1(id INTEGER, updated TEXT)".into();
    form.ddl.seed(next);
    assert_eq!(form.ddl.editor("t1").unwrap().text, draft);
    assert_eq!(form.ddl.override_for("t1", "t1"), Some(draft));
    assert!(form.ddl.dirty);
    assert!(!form.reviewing && !form.running);
}
