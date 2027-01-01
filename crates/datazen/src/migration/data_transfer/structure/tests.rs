use super::super::model::WriteMode;
use super::*;
use crate::migration::data_transfer::transfer::ir::{IRColumn, IRDefault, IRTable, IRType};
use datazen_driver_api::Value;

struct DummyTarget;

impl SyncTargetAdapter for DummyTarget {
    fn ir_type_to_native(&self, ir: &IRType) -> String {
        match ir {
            IRType::Int32 => "INT".into(),
            _ => "TEXT".into(),
        }
    }
    fn format_default(&self, d: &IRDefault) -> Option<String> {
        match d {
            IRDefault::Literal(s) => Some(s.clone()),
            _ => None,
        }
    }
    fn format_literal(&self, _v: &Option<Value>, _ir: &IRType) -> String {
        "NULL".into()
    }
}

#[test]
fn drop_sql_uses_adapter_quoting() {
    let sql = build_drop_table_sql("users", &DummyTarget);
    assert_eq!(sql, r#"DROP TABLE IF EXISTS "users""#);
}

#[test]
fn source_ir_uses_target_table_name() {
    let schema = TableSchema {
        table_name: "src_name".into(),
        columns: vec![datazen_driver_api::ColumnSchema {
            name: "id".into(),
            data_type: "int".into(),
            nullable: false,
            default_value: None,
            comment: None,
            is_primary_key: true,
            is_auto_increment: false,
        }],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };

    struct SrcAdapter;
    impl SyncSourceAdapter for SrcAdapter {
        fn column_to_ir(
            &self,
            column: &datazen_driver_api::ColumnSchema,
            _native_full_type: Option<&str>,
        ) -> IRColumn {
            IRColumn {
                name: column.name.clone(),
                ir_type: IRType::Int32,
                nullable: column.nullable,
                default_expr: None,
                is_primary_key: column.is_primary_key,
                is_auto_increment: false,
                comment: None,
            }
        }
    }

    let ir = source_schema_to_target_ir(&SrcAdapter, &schema, None, "tgt_name");
    assert_eq!(ir.name, "tgt_name");
    assert_eq!(ir.columns[0].name, "id");
}

#[test]
fn enrich_create_new_fills_target_native_types() {
    let schema = TableSchema {
        table_name: "reviews".into(),
        columns: vec![
            datazen_driver_api::ColumnSchema {
                name: "id".into(),
                data_type: "bigint".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: true,
                is_auto_increment: false,
            },
            datazen_driver_api::ColumnSchema {
                name: "rating".into(),
                data_type: "smallint".into(),
                nullable: true,
                default_value: None,
                comment: None,
                is_primary_key: false,
                is_auto_increment: false,
            },
        ],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let mut schemas = HashMap::new();
    schemas.insert("reviews".into(), schema);

    struct SrcAdapter;
    impl SyncSourceAdapter for SrcAdapter {
        fn column_to_ir(
            &self,
            column: &datazen_driver_api::ColumnSchema,
            _native_full_type: Option<&str>,
        ) -> IRColumn {
            let ir_type = match column.data_type.as_str() {
                "bigint" => IRType::Int64,
                "smallint" => IRType::Int16,
                _ => IRType::Text,
            };
            IRColumn {
                name: column.name.clone(),
                ir_type,
                nullable: column.nullable,
                default_expr: None,
                is_primary_key: column.is_primary_key,
                is_auto_increment: false,
                comment: None,
            }
        }
    }

    let mut results = vec![TableInspectResult {
        source_table: "reviews".into(),
        target_table: "reviews".into(),
        status: TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![
            super::super::model::ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: None,
            },
            super::super::model::ColumnMapping {
                source_column: "rating".into(),
                target_column: "rating".into(),
                skip: false,
                target_native_type: None,
            },
        ],
        source_columns: vec!["id".into(), "rating".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    }];

    struct TgtAdapter;
    impl SyncTargetAdapter for TgtAdapter {
        fn ir_type_to_native(&self, ir: &IRType) -> String {
            match ir {
                IRType::Int64 => "BIGINT".into(),
                IRType::Int16 => "SMALLINT".into(),
                _ => "TEXT".into(),
            }
        }
        fn format_default(&self, d: &IRDefault) -> Option<String> {
            match d {
                IRDefault::Literal(s) => Some(s.clone()),
                _ => None,
            }
        }
        fn format_literal(&self, _v: &Option<Value>, _ir: &IRType) -> String {
            "NULL".into()
        }
    }

    enrich_create_new_target_types(&mut results, &schemas, &SrcAdapter, &TgtAdapter);
    assert_eq!(
        results[0].column_mappings[0].target_native_type.as_deref(),
        Some("BIGINT")
    );
    assert_eq!(
        results[0].column_mappings[1].target_native_type.as_deref(),
        Some("SMALLINT")
    );
}

#[test]
fn apply_column_type_overrides_sets_ir_other() {
    let mut ir = IRTable {
        name: "t".into(),
        columns: vec![IRColumn {
            name: "id".into(),
            ir_type: IRType::Int32,
            nullable: false,
            default_expr: None,
            is_primary_key: true,
            is_auto_increment: false,
            comment: None,
        }],
        primary_keys: vec!["id".into()],
        table_options: None,
    };
    let mapping = super::super::model::TableMapping {
        source_table: "t".into(),
        target_table: "t".into(),
        create_new: true,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "id".into(),
            skip: false,
            target_native_type: Some("BIGINT".into()),
        }],
        ddl_override: None,
        source_filter: None,
        recordset: None,
    };
    apply_column_type_overrides(&mut ir, &mapping, &DummyTarget).unwrap();
    assert_eq!(ir.columns[0].ir_type, IRType::Other("BIGINT".into()));
}

#[test]
fn apply_column_type_overrides_keeps_ir_when_native_matches_adapter() {
    let mut ir = IRTable {
        name: "t".into(),
        columns: vec![IRColumn {
            name: "created_at".into(),
            ir_type: IRType::Timestamp {
                with_timezone: false,
            },
            nullable: false,
            default_expr: Some(IRDefault::CurrentTimestamp),
            is_primary_key: false,
            is_auto_increment: false,
            comment: None,
        }],
        primary_keys: vec![],
        table_options: None,
    };
    let mapping = super::super::model::TableMapping {
        source_table: "t".into(),
        target_table: "t".into(),
        create_new: true,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "created_at".into(),
            target_column: "created_at".into(),
            skip: false,
            target_native_type: Some("DATETIME".into()),
        }],
        ddl_override: None,
        source_filter: None,
        recordset: None,
    };

    struct TgtAdapter;
    impl SyncTargetAdapter for TgtAdapter {
        fn ir_type_to_native(&self, ir: &IRType) -> String {
            match ir {
                IRType::Timestamp { .. } => "DATETIME".into(),
                _ => "TEXT".into(),
            }
        }
        fn format_default(&self, d: &IRDefault) -> Option<String> {
            match d {
                IRDefault::CurrentTimestamp => Some("CURRENT_TIMESTAMP".into()),
                _ => None,
            }
        }
        fn allows_column_default(&self, ir: &IRType) -> bool {
            matches!(ir, IRType::Timestamp { .. })
        }
        fn format_literal(&self, _v: &Option<Value>, _ir: &IRType) -> String {
            "NULL".into()
        }
    }

    apply_column_type_overrides(&mut ir, &mapping, &TgtAdapter).unwrap();
    assert!(matches!(
        ir.columns[0].ir_type,
        IRType::Timestamp {
            with_timezone: false
        }
    ));
    assert!(ir.columns[0].default_expr.is_some());
}

#[test]
fn create_new_eligible_for_data_in_structure_and_data() {
    let table = TableInspectResult {
        source_table: "a".into(),
        target_table: "b".into(),
        status: TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![],
        source_columns: vec![],
        source_primary_keys: vec![],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    };
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "db".into(),
            schema: None,
        },
        target: Some(super::super::model::Endpoint {
            db_session_id: "t".into(),
            database: "db".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::StructureAndData,
        write_mode: WriteMode::Insert,
        tables: vec![],
        options: super::super::model::TransferOptions::default(),
    };
    assert!(table_eligible_for_data(&table, &job));
}

#[tokio::test]
async fn unknown_create_outcome_stops_following_structure_tables() {
    use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
    use std::sync::atomic::AtomicBool;

    struct SourceAdapter;
    impl SyncSourceAdapter for SourceAdapter {
        fn column_to_ir(
            &self,
            column: &datazen_driver_api::ColumnSchema,
            _native_full_type: Option<&str>,
        ) -> IRColumn {
            IRColumn {
                name: column.name.clone(),
                ir_type: IRType::Int32,
                nullable: column.nullable,
                default_expr: None,
                is_primary_key: false,
                is_auto_increment: false,
                comment: None,
            }
        }
    }

    let schema = TableSchema {
        table_name: "a".into(),
        columns: vec![datazen_driver_api::ColumnSchema {
            name: "id".into(),
            data_type: "int".into(),
            nullable: false,
            default_value: None,
            comment: None,
            is_primary_key: false,
            is_auto_increment: false,
        }],
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let inspected: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|name| TableInspectResult {
            source_table: name.into(),
            target_table: name.into(),
            status: TableMappingStatus::CreateNew,
            create_new: true,
            enabled: true,
            column_mappings: vec![super::super::model::ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: None,
            }],
            source_primary_keys: vec![],
            source_columns: vec!["id".into()],
            target_columns: vec![],
            source_column_types: HashMap::new(),
            target_column_types: HashMap::new(),
            incompatible_reason: None,
            source_row_count: None,
            recordset: None,
        })
        .collect();
    let mut job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "source".into(),
            database: "db".into(),
            schema: None,
        },
        target: Some(super::super::model::Endpoint {
            db_session_id: "target".into(),
            database: "db".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::StructureAndData,
        write_mode: WriteMode::Insert,
        tables: vec![
            super::super::model::TableMapping::auto("a"),
            super::super::model::TableMapping::auto("b"),
        ],
        options: super::super::model::TransferOptions::default(),
    };
    job.options.stop_on_error = false;
    let source_schemas =
        HashMap::from([("a".into(), schema.clone()), ("b".into(), schema.clone())]);
    let source_driver = MockDriver::new("postgres", MockDriverOptions::default());
    let target_driver = MockDriver::new(
        "mysql",
        MockDriverOptions {
            execute_error: Some("injected CREATE acknowledgement loss".into()),
            ..Default::default()
        },
    );
    let source_handle = ConnectionHandle {
        id: "source".into(),
        pool_id: "source".into(),
    };
    let target_handle = ConnectionHandle {
        id: "target".into(),
        pool_id: "target".into(),
    };
    let write_started = AtomicBool::new(false);

    let results = create_target_tables_with_write_observer(
        &SourceAdapter,
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        target_driver.as_ref(),
        &target_handle,
        &job,
        &inspected,
        &source_schemas,
        None,
        Some(&write_started),
    )
    .await
    .unwrap();

    assert_eq!(results.len(), 2);
    assert_eq!(results[0].outcome, Some(TableExecutionOutcome::Unknown));
    assert_eq!(results[0].rows_inserted, None);
    assert_eq!(results[1].outcome, Some(TableExecutionOutcome::NotStarted));
    assert_eq!(target_driver.execute_calls(), 1);
    assert!(write_started.load(Ordering::SeqCst));
}

#[tokio::test]
async fn structure_preflight_failures_are_not_started_and_success_can_continue() {
    use crate::migration::data_transfer::transfer::ir::IRColumn;
    use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};

    struct SourceAdapter {
        reject_columns: bool,
    }
    impl SyncSourceAdapter for SourceAdapter {
        fn validate_transfer_source_column(
            &self,
            _column: &datazen_driver_api::ColumnSchema,
        ) -> Result<(), String> {
            if self.reject_columns {
                Err("source array columns are not decodable".into())
            } else {
                Ok(())
            }
        }

        fn column_to_ir(
            &self,
            column: &datazen_driver_api::ColumnSchema,
            _native_full_type: Option<&str>,
        ) -> IRColumn {
            IRColumn {
                name: column.name.clone(),
                ir_type: IRType::Int32,
                nullable: column.nullable,
                default_expr: None,
                is_primary_key: false,
                is_auto_increment: false,
                comment: None,
            }
        }
    }

    let schema = TableSchema {
        table_name: "fixture".into(),
        columns: vec![datazen_driver_api::ColumnSchema {
            name: "id".into(),
            data_type: "integer".into(),
            nullable: false,
            default_value: None,
            comment: None,
            is_primary_key: false,
            is_auto_increment: false,
        }],
        primary_keys: vec![],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let inspected: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(|name| TableInspectResult {
            source_table: name.into(),
            target_table: name.into(),
            status: TableMappingStatus::CreateNew,
            create_new: true,
            enabled: true,
            column_mappings: vec![super::super::model::ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: None,
            }],
            source_primary_keys: vec![],
            source_columns: vec!["id".into()],
            target_columns: vec![],
            source_column_types: HashMap::new(),
            target_column_types: HashMap::new(),
            incompatible_reason: None,
            source_row_count: None,
            recordset: None,
        })
        .collect();
    let mut mappings: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(super::super::model::TableMapping::auto)
        .collect();
    mappings[1].column_mappings = vec![super::super::model::ColumnMapping {
        source_column: "missing".into(),
        target_column: "id".into(),
        skip: false,
        target_native_type: None,
    }];
    let mut job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "source".into(),
            database: "db".into(),
            schema: None,
        },
        target: Some(super::super::model::Endpoint {
            db_session_id: "target".into(),
            database: "db".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: mappings,
        options: super::super::model::TransferOptions::default(),
    };
    job.options.stop_on_error = false;
    let source_schemas = HashMap::from([
        ("a".into(), schema.clone()),
        ("b".into(), schema.clone()),
        ("c".into(), schema),
    ]);
    let source_driver = MockDriver::new("postgres", MockDriverOptions::default());
    let target_driver = MockDriver::new("mysql", MockDriverOptions::default());
    let source_handle = ConnectionHandle {
        id: "source".into(),
        pool_id: "source".into(),
    };
    let target_handle = ConnectionHandle {
        id: "target".into(),
        pool_id: "target".into(),
    };
    let write_started = AtomicBool::new(false);
    let preflight_error = create_target_tables_with_write_observer(
        &SourceAdapter {
            reject_columns: true,
        },
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        target_driver.as_ref(),
        &target_handle,
        &job,
        &inspected,
        &source_schemas,
        None,
        Some(&write_started),
    )
    .await
    .unwrap_err();
    assert!(preflight_error.to_string().contains("not decodable"));
    assert_eq!(target_driver.execute_calls(), 0);
    assert!(!write_started.load(Ordering::SeqCst));

    let valid_inspected = vec![inspected[2].clone()];
    let mut valid_job = job.clone();
    valid_job.tables = vec![super::super::model::TableMapping::auto("c")];
    let results = create_target_tables_with_write_observer(
        &SourceAdapter {
            reject_columns: false,
        },
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        target_driver.as_ref(),
        &target_handle,
        &valid_job,
        &valid_inspected,
        &source_schemas,
        None,
        Some(&write_started),
    )
    .await
    .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].outcome, Some(TableExecutionOutcome::Committed));
    assert_eq!(target_driver.execute_calls(), 1);
    assert!(write_started.load(Ordering::SeqCst));

    let cancelled_target = MockDriver::new("mysql", MockDriverOptions::default());
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let cancelled_write_started = AtomicBool::new(false);
    let cancelled_results = create_target_tables_with_write_observer(
        &SourceAdapter {
            reject_columns: false,
        },
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        cancelled_target.as_ref(),
        &target_handle,
        &valid_job,
        &valid_inspected,
        &source_schemas,
        Some(cancelled),
        Some(&cancelled_write_started),
    )
    .await
    .unwrap();
    assert_eq!(cancelled_results.len(), 1);
    assert_eq!(
        cancelled_results[0].outcome,
        Some(TableExecutionOutcome::NotStarted)
    );
    assert_eq!(cancelled_target.execute_calls(), 0);
    assert!(!cancelled_write_started.load(Ordering::SeqCst));

    valid_job.mode = TransferMode::StructureAndData;
    valid_job.write_mode = WriteMode::DropCreateInsert;
    let skipped_structure = create_target_tables_with_write_observer(
        &SourceAdapter {
            reject_columns: false,
        },
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        cancelled_target.as_ref(),
        &target_handle,
        &valid_job,
        &valid_inspected,
        &source_schemas,
        None,
        None,
    )
    .await
    .unwrap();
    assert!(skipped_structure.is_empty());

    let mut data_only = valid_job.clone();
    data_only.mode = TransferMode::Data;
    data_only.write_mode = WriteMode::Insert;
    let no_structure = create_target_tables(
        &SourceAdapter {
            reject_columns: false,
        },
        &DummyTarget,
        source_driver.as_ref(),
        &source_handle,
        target_driver.as_ref(),
        &target_handle,
        &data_only,
        &valid_inspected,
        &source_schemas,
        None,
    )
    .await
    .unwrap();
    assert!(no_structure.is_empty());
}

#[test]
fn mapped_create_projects_renames_and_does_not_invent_partial_primary_key() {
    let mut ir = IRTable {
        name: "copy".into(),
        columns: ["id", "tenant", "payload"]
            .iter()
            .map(|name| IRColumn {
                name: (*name).into(),
                ir_type: IRType::Int32,
                nullable: false,
                default_expr: None,
                is_primary_key: *name != "payload",
                is_auto_increment: false,
                comment: None,
            })
            .collect(),
        primary_keys: vec!["id".into(), "tenant".into()],
        table_options: None,
    };
    let mut mapping = super::super::model::TableMapping::auto("source");
    mapping.column_mappings = vec![
        super::super::model::ColumnMapping {
            source_column: "payload".into(),
            target_column: "renamed".into(),
            skip: false,
            target_native_type: None,
        },
        super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "new_id".into(),
            skip: false,
            target_native_type: None,
        },
        super::super::model::ColumnMapping {
            source_column: "tenant".into(),
            target_column: "tenant".into(),
            skip: true,
            target_native_type: None,
        },
    ];
    apply_column_type_overrides(&mut ir, &mapping, &DummyTarget).unwrap();
    assert_eq!(
        ir.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        vec!["renamed", "new_id"]
    );
    assert!(ir.primary_keys.is_empty());
    let sql = crate::migration::data_transfer::transfer::ddl::build_create_table_ddl_ref(
        &ir,
        &DummyTarget,
        "\"dest\".\"copy\"",
    );
    assert!(sql.starts_with("CREATE TABLE \"dest\".\"copy\""));
    assert!(!sql.contains("tenant"));
    assert!(!sql.contains("PRIMARY KEY"));
    mapping.column_mappings[1].target_column = "renamed".into();
    assert!(apply_column_type_overrides(&mut ir, &mapping, &DummyTarget).is_err());
}
