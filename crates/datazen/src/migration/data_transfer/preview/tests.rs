use super::*;
use crate::migration::data_transfer::model::{Endpoint, TableMapping, TransferOptions};
use crate::migration::data_transfer::transfer::ir::{IRColumn, IRDefault, IRType};
use datazen_driver_api::Value;

struct DummyTarget;

impl SyncTargetAdapter for DummyTarget {
    fn ir_type_to_native(&self, ir: &IRType) -> String {
        match ir {
            IRType::Int32 => "INT".into(),
            IRType::Other(native) => native.clone(),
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

struct DummySource;

impl SyncSourceAdapter for DummySource {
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

fn sample_job(mode: TransferMode, write_mode: WriteMode) -> TransferJob {
    TransferJob {
        source: Endpoint {
            db_session_id: "s".into(),
            database: "src".into(),
            schema: None,
        },
        target: Some(Endpoint {
            db_session_id: "t".into(),
            database: "tgt".into(),
            schema: None,
        }),
        sql_file_target: None,
        mode,
        write_mode,
        tables: vec![TableMapping::auto("users")],
        options: TransferOptions::default(),
    }
}

#[test]
fn preview_blocks_destructive_without_confirm() {
    let job = sample_job(TransferMode::Data, WriteMode::TruncateInsert);
    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users".into(),
        status: TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "id".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec!["id".into()],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: Some(10),
        recordset: None,
    }];
    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Direct {
            family: "postgresql".into(),
        },
        &HashMap::new(),
        true,
        None,
    )
    .unwrap();
    assert!(!preview.can_execute);
    assert!(preview.block_reason.unwrap().contains("destructive"));
}

#[test]
fn preview_allows_ir_when_adapters_available() {
    let job = sample_job(TransferMode::Data, WriteMode::Insert);
    let source_schemas = HashMap::from([(
        "users".into(),
        TableSchema {
            table_name: "users".into(),
            columns: vec![datazen_driver_api::ColumnSchema {
                name: "id".into(),
                data_type: "integer".into(),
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
        },
    )]);
    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users".into(),
        status: TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "id".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec!["id".into()],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: Some(10),
        recordset: None,
    }];
    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Ir,
        &source_schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &DummySource,
            tgt_adapter: &DummyTarget,
        }),
    )
    .unwrap();
    assert!(preview.can_execute, "{:?}", preview.block_reason);
    assert!(preview.block_reason.is_none());
}

#[test]
fn data_only_preview_skips_unportable_source_table_options() {
    let job = sample_job(TransferMode::Data, WriteMode::Insert);
    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users".into(),
        status: TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "id".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec!["id".into()],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: Some(1),
        recordset: None,
    }];
    let mut schemas = HashMap::new();
    schemas.insert(
        "users".into(),
        TableSchema {
            table_name: "users".into(),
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
            table_options: datazen_driver_api::TableOptions {
                charset: Some("utf8mb4".into()),
                collation: Some("utf8mb4_0900_ai_ci".into()),
                comment: Some("source-only comment".into()),
                ..Default::default()
            },
        },
    );

    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Ir,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &DummySource,
            tgt_adapter: &DummyTarget,
        }),
    )
    .expect("data-only preview does not render source DDL");

    assert!(preview.can_execute, "{:?}", preview.block_reason);
    assert!(preview.block_reason.is_none());
    assert!(preview.ddl.is_empty());
    assert_eq!(preview.write_plans.len(), 1);

    let mut drop_create_job = job;
    drop_create_job.write_mode = WriteMode::DropCreateInsert;
    drop_create_job.options.confirmed_destructive = true;
    let error = build_preview(
        &drop_create_job,
        &inspected,
        &SyncPairing::Ir,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &DummySource,
            tgt_adapter: &DummyTarget,
        }),
    )
    .expect_err("DropCreateInsert still validates source DDL options");
    assert!(error.to_string().contains("source table collation"));
}

#[test]
fn preview_marks_scoped_rows_and_exposes_recordset_summary() {
    let mut job = sample_job(TransferMode::Data, WriteMode::Insert);
    job.tables[0].recordset = Some(super::super::model::TransferRecordset {
        order_by: None,
        start: None,
        end: None,
        tuple_range: None,
        limit: Some(25),
    });
    let schema = TableSchema {
        table_name: "users".into(),
        columns: vec![datazen_driver_api::ColumnSchema {
            name: "id".into(),
            data_type: "INTEGER".into(),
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
    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users".into(),
        status: TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![super::super::model::ColumnMapping {
            source_column: "id".into(),
            target_column: "id".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec!["id".into()],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: Some(100),
        recordset: job.tables[0].recordset.clone(),
    }];
    let mut schemas = HashMap::new();
    schemas.insert("users".into(), schema);
    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Direct {
            family: "postgresql".into(),
        },
        &schemas,
        true,
        None,
    )
    .unwrap();
    assert_eq!(preview.write_plans[0].estimated_rows, None);
    assert_eq!(
        preview.write_plans[0].recordset_preview.as_deref(),
        Some(r#"ORDER BY "id" ASC LIMIT 25"#)
    );
}

#[test]
fn preview_emits_real_create_ddl_with_adapters() {
    let job = sample_job(TransferMode::Structure, WriteMode::Insert);
    let schema = TableSchema {
        table_name: "users".into(),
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
    let mut schemas = HashMap::new();
    schemas.insert("users".into(), schema);

    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users_copy".into(),
        status: TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    }];

    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Ir,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &DummySource,
            tgt_adapter: &DummyTarget,
        }),
    )
    .unwrap();

    assert_eq!(preview.ddl.len(), 1);
    assert!(preview.ddl[0].ddl.contains("CREATE TABLE"));
    assert!(preview.ddl[0].ddl.contains("\"users_copy\""));
    assert!(!preview.ddl[0].ddl.contains("-- CREATE TABLE"));
}

#[test]
fn preview_create_ddl_honors_target_native_type_override() {
    let mut job = sample_job(TransferMode::Structure, WriteMode::Insert);
    job.tables = vec![TableMapping {
        source_table: "users".into(),
        target_table: "users_copy".into(),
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
    }];
    let schema = TableSchema {
        table_name: "users".into(),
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
    let mut schemas = HashMap::new();
    schemas.insert("users".into(), schema);

    let inspected = vec![TableInspectResult {
        source_table: "users".into(),
        target_table: "users_copy".into(),
        status: TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    }];

    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Ir,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &DummySource,
            tgt_adapter: &DummyTarget,
        }),
    )
    .unwrap();

    assert_eq!(preview.ddl.len(), 1);
    assert!(preview.ddl[0].ddl.contains("BIGINT"));
    assert!(!preview.ddl[0].ddl.contains(" INT"));
}

#[test]
fn preview_timestamp_keeps_datetime_when_target_native_type_matches() {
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
        fn default_capable_type_for(&self, ir: &IRType) -> Option<IRType> {
            match ir {
                IRType::Other(_) => Some(IRType::Varchar {
                    length: Some(16383),
                }),
                _ => None,
            }
        }
        fn format_literal(&self, _v: &Option<Value>, _ir: &IRType) -> String {
            "NULL".into()
        }
    }

    struct TsSource;
    impl SyncSourceAdapter for TsSource {
        fn column_to_ir(
            &self,
            column: &datazen_driver_api::ColumnSchema,
            _native_full_type: Option<&str>,
        ) -> IRColumn {
            IRColumn {
                name: column.name.clone(),
                ir_type: IRType::Timestamp {
                    with_timezone: false,
                },
                nullable: false,
                default_expr: Some(IRDefault::CurrentTimestamp),
                is_primary_key: false,
                is_auto_increment: false,
                comment: None,
            }
        }
    }

    let mut job = sample_job(TransferMode::Structure, WriteMode::Insert);
    job.tables = vec![TableMapping {
        source_table: "reviews".into(),
        target_table: "reviews".into(),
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
    }];
    let schema = TableSchema {
        table_name: "reviews".into(),
        columns: vec![datazen_driver_api::ColumnSchema {
            name: "created_at".into(),
            data_type: "timestamp".into(),
            nullable: false,
            default_value: Some("now()".into()),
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
    let mut schemas = HashMap::new();
    schemas.insert("reviews".into(), schema);

    let inspected = vec![TableInspectResult {
        source_table: "reviews".into(),
        target_table: "reviews".into(),
        status: TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![],
        source_columns: vec!["created_at".into()],
        source_primary_keys: vec![],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    }];

    let preview = build_preview(
        &job,
        &inspected,
        &SyncPairing::Ir,
        &schemas,
        true,
        Some(TransferPreviewAdapters {
            src_adapter: &TsSource,
            tgt_adapter: &TgtAdapter,
        }),
    )
    .unwrap();

    assert_eq!(preview.ddl.len(), 1);
    assert!(
        preview.ddl[0].ddl.contains("DATETIME"),
        "ddl={}",
        preview.ddl[0].ddl
    );
    assert!(
        !preview.ddl[0].ddl.contains("VARCHAR"),
        "ddl={}",
        preview.ddl[0].ddl
    );
    assert!(
        preview.ddl[0].ddl.contains("DEFAULT CURRENT_TIMESTAMP"),
        "ddl={}",
        preview.ddl[0].ddl
    );
}
