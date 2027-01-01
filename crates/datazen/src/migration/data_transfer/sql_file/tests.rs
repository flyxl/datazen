use super::*;
use crate::migration::data_transfer::model::TableMapping;
use crate::migration::data_transfer::transfer::adapter::SyncSourceAdapter;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{ColumnSchema, TableSchema};
use datazen_driver_mysql::MysqlSyncAdapter;
use datazen_driver_postgres::PgSyncAdapter;
use flate2::read::GzDecoder;
use std::io::Read;

#[test]
fn path_registry_rejects_non_sql_and_resolves_opaque_token() {
    let dir = tempfile::tempdir().unwrap();
    assert!(register_path(dir.path().join("out.txt")).is_err());
    let token = register_path(dir.path().join("out.sql")).unwrap();
    assert_eq!(resolve_path(&token).unwrap(), dir.path().join("out.sql"));
    assert!(resolve_path("/absolute-path-is-not-a-token").is_err());

    let gzip_token = register_path(dir.path().join("out.sql.gz")).unwrap();
    assert_eq!(
        resolve_path(&gzip_token).unwrap(),
        dir.path().join("out.sql.gz")
    );
}

#[test]
fn output_suffix_is_bound_to_compression_and_unknown_enums_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let sql = dir.path().join("out.sql");
    let gzip = dir.path().join("out.sql.gz");
    assert!(validate_output_path(&sql, SqlFileCompression::None).is_ok());
    assert!(validate_output_path(&sql, SqlFileCompression::Gzip).is_err());
    assert!(validate_output_path(&gzip, SqlFileCompression::Gzip).is_ok());
    assert!(validate_output_path(&gzip, SqlFileCompression::None).is_err());
    assert!(serde_json::from_str::<SqlFileEncoding>(r#""utf16Le""#).is_ok());
    assert!(serde_json::from_str::<SqlFileEncoding>(r#""cp936""#).is_err());
    assert!(serde_json::from_str::<SqlFileCompression>(r#""brotli""#).is_err());
}

#[test]
fn sql_file_identity_wrapper_receives_actual_mapped_target_columns() {
    let mappings = vec![
        ColumnMapping {
            source_column: "ordinary_source_column".into(),
            target_column: "target_identity".into(),
            skip: false,
            target_native_type: None,
        },
        ColumnMapping {
            source_column: "source_identity".into(),
            target_column: "ordinary_target_column".into(),
            skip: false,
            target_native_type: None,
        },
        ColumnMapping {
            source_column: "unused_source_column".into(),
            target_column: "unmapped_target_identity".into(),
            skip: true,
            target_native_type: None,
        },
    ];
    let active_mappings = active_column_mappings(&mappings);
    assert_eq!(
        mapped_insert_target_columns(&active_mappings),
        vec![
            "target_identity".to_string(),
            "ordinary_target_column".to_string()
        ]
    );
}

#[tokio::test]
async fn postgres_sql_file_emits_identity_sequence_sync_after_data_inserts() {
    let source_schema = TableSchema {
        table_name: "source".into(),
        columns: vec![ColumnSchema {
            name: "id".into(),
            data_type: "BIGINT".into(),
            nullable: false,
            default_value: Some("nextval('source_id_seq'::regclass)".into()),
            comment: None,
            is_primary_key: true,
            is_auto_increment: true,
        }],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: Default::default(),
    };
    let source = MockDriver::new(
        "postgresql",
        MockDriverOptions {
            columns: source_schema.columns.clone(),
            query_rows: vec![
                vec![Some(Value::Integer(41))],
                vec![Some(Value::Integer(42))],
            ],
            ..Default::default()
        },
    );
    let target = datazen_driver_postgres::PostgresDriver::new();
    let adapter = PgSyncAdapter;
    let table = TableInspectResult {
        source_table: "source".into(),
        target_table: "table.with\"quote".into(),
        status: super::super::model::TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![ColumnMapping {
            source_column: "id".into(),
            target_column: "id.with\"quote".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["id".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec!["id.with\"quote".into()],
        source_column_types: HashMap::from([("id".into(), "BIGINT".into())]),
        target_column_types: HashMap::from([(
            "id.with\"quote".into(),
            crate::migration::data_transfer::model::TransferTargetColumnType {
                native_type: "BIGINT".into(),
                character_set: None,
                collation: None,
            },
        )]),
        incompatible_reason: None,
        source_row_count: Some(2),
        recordset: None,
    };
    let suffix = Uuid::new_v4().simple().to_string();
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join(format!("identity-{suffix}.sql"));
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "source".into(),
            database: "source_db".into(),
            schema: Some("legacy_source_schema".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: Some("postgresql".into()),
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![TableMapping {
            source_table: "source".into(),
            target_table: table.target_table.clone(),
            create_new: false,
            enabled: true,
            column_mappings: table.column_mappings.clone(),
            ddl_override: None,
            source_filter: None,
            recordset: None,
        }],
        options: Default::default(),
    };
    let schemas = HashMap::from([("source".into(), source_schema)]);
    let result = execute_with_target(
        source.as_ref(),
        &target,
        Some(&adapter),
        Some(&adapter),
        &ConnectionHandle {
            id: "source".into(),
            pool_id: "source".into(),
        },
        &job,
        &[table],
        &schemas,
        destination.clone(),
        None,
        None,
    )
    .await
    .expect("SQL-file transfer should finish");

    assert!(!result.partial);
    let script = fs::read_to_string(destination).unwrap();
    let insert_at = script.find("INSERT INTO").unwrap();
    let sync_at = script.find("pg_get_serial_sequence").unwrap();
    let commit_at = script.rfind("COMMIT;").unwrap();
    assert!(insert_at < sync_at && sync_at < commit_at, "{script}");
    assert!(script.contains(
        "INSERT INTO \"legacy_source_schema\".\"table.with\"\"quote\" (\"id.with\"\"quote\") /*DATAZEN_TRANSFER_IDENTITY_OVERRIDE_"
    ));
    assert!(script.contains("*/ VALUES (41), (42)"));
    assert_eq!(script.matches("INSERT INTO").count(), 1, "{script}");
    assert!(script.contains("pg_catalog.replace(v_insert_sql"));
    assert!(script.contains("OVERRIDING SYSTEM VALUE"));
    assert!(script
        .contains("v_relation text := '\"legacy_source_schema\".\"table.with\"\"quote\"'"));
    assert!(script.contains("'id.with\"quote'"));
    assert!(script.contains("ALTER SEQUENCE %s RESTART WITH %s"));
}

#[test]
fn generated_insert_uses_driver_literals_and_mapped_columns() {
    let driver = MockDriver::new("postgres", Default::default());
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "db".into(),
            schema: Some("public".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: None,
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![],
        options: Default::default(),
    };
    let table = TableInspectResult {
        source_table: "users".into(),
        target_table: "people".into(),
        status: super::super::model::TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![ColumnMapping {
            source_column: "name".into(),
            target_column: "display_name".into(),
            skip: false,
            target_native_type: None,
        }],
        source_columns: vec!["name".into()],
        source_primary_keys: vec![],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    };
    let mappings = active_column_mappings(&table.column_mappings);
    let sql = insert_sql(
        driver.as_ref(),
        &job,
        &table,
        &mappings,
        &[Some(Value::String("O'Reilly".into()))],
    )
    .unwrap();
    assert!(sql.contains("\"display_name\""));
    assert!(sql.contains("$datazen$O'Reilly$datazen$"));
}

#[test]
fn explicit_mysql_target_changes_identifiers_literals_and_ddl() {
    let target_driver = datazen_driver_mysql::MysqlDriver::new(false);
    let source_adapter = PgSyncAdapter;
    let target_adapter = MysqlSyncAdapter { is_mariadb: false };
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "db".into(),
            schema: Some("public".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: Some("mysql".into()),
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: vec![TableMapping {
            source_table: "users".into(),
            target_table: "users".into(),
            create_new: true,
            enabled: true,
            column_mappings: vec![
                ColumnMapping {
                    source_column: "id".into(),
                    target_column: "id".into(),
                    skip: false,
                    target_native_type: None,
                },
                ColumnMapping {
                    source_column: "enabled".into(),
                    target_column: "is_enabled".into(),
                    skip: false,
                    target_native_type: None,
                },
            ],
            ddl_override: None,
            source_filter: None,
            recordset: None,
        }],
        options: Default::default(),
    };
    let schema = TableSchema {
        table_name: "users".into(),
        columns: vec![
            ColumnSchema {
                name: "id".into(),
                data_type: "integer".into(),
                nullable: false,
                default_value: None,
                comment: None,
                is_primary_key: true,
                is_auto_increment: false,
            },
            ColumnSchema {
                name: "enabled".into(),
                data_type: "boolean".into(),
                nullable: false,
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
    let table = TableInspectResult {
        source_table: "users".into(),
        target_table: "users".into(),
        status: super::super::model::TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: vec![
            ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: None,
            },
            ColumnMapping {
                source_column: "enabled".into(),
                target_column: "is_enabled".into(),
                skip: false,
                target_native_type: None,
            },
        ],
        source_columns: vec!["id".into(), "enabled".into()],
        source_primary_keys: vec!["id".into()],
        target_columns: vec![],
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    };
    let ddl = create_table_sql_with_target(
        &source_adapter,
        &target_adapter,
        &target_driver,
        &job,
        &table,
        &schema,
    )
    .unwrap();
    assert!(ddl.contains("CREATE TABLE `users`"), "{ddl}");
    assert!(ddl.contains("`id` INT NOT NULL"), "{ddl}");
    assert!(ddl.contains("`is_enabled` TINYINT(1) NOT NULL"), "{ddl}");
    assert!(ddl.contains("PRIMARY KEY (`id`)"), "{ddl}");

    let ir_types = source_adapter
        .table_to_ir(&schema, None)
        .columns
        .into_iter()
        .map(|column| (column.name, column.ir_type))
        .collect::<HashMap<_, _>>();
    let mappings = active_column_mappings(&table.column_mappings);
    let sql = insert_sql_with_target(
        &target_driver,
        &target_adapter,
        &ir_types,
        &job,
        &table,
        &mappings,
        &[Some(Value::Integer(7)), Some(Value::Bool(true))],
    )
    .unwrap();
    assert!(
        sql.contains("INSERT INTO `users` (`id`, `is_enabled`) VALUES (7, 1)"),
        "{sql}"
    );
}

#[test]
fn mysql_sql_file_ddl_preserves_varchar_override_default_and_rejects_longtext() {
    let target_driver = datazen_driver_mysql::MysqlDriver::new(false);
    let source_adapter = PgSyncAdapter;
    let target_adapter = MysqlSyncAdapter { is_mariadb: false };
    let (table, mut schema) = structure_table("records", "records_copy", &[("id", "date")]);
    schema.columns[0].default_value = Some("'2024-01-01'::date".into());

    let make_job = |native_type: &str| {
        let table_mapping = TableMapping {
            source_table: "records".into(),
            target_table: "records_copy".into(),
            create_new: true,
            enabled: true,
            column_mappings: vec![ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: Some(native_type.into()),
            }],
            ddl_override: None,
            source_filter: None,
            recordset: None,
        };
        TransferJob {
            source: super::super::model::Endpoint {
                db_session_id: "source".into(),
                database: "source_db".into(),
                schema: Some("public".into()),
            },
            target: None,
            sql_file_target: Some(super::super::model::SqlFileTarget {
                file_token: "opaque".into(),
                database_type: Some("mysql".into()),
                database: None,
                schema: None,
                encoding: None,
                compression: None,
            }),
            mode: TransferMode::Structure,
            write_mode: WriteMode::Insert,
            tables: vec![table_mapping],
            options: Default::default(),
        }
    };

    let error = create_table_sql_with_target(
        &source_adapter,
        &target_adapter,
        &target_driver,
        &make_job("LONGTEXT"),
        &table,
        &schema,
    )
    .expect_err("SQL-file CREATE must reject a default that LONGTEXT cannot store");
    assert!(error.to_string().contains("default on 'records.id'"));

    let ddl = create_table_sql_with_target(
        &source_adapter,
        &target_adapter,
        &target_driver,
        &make_job("VARCHAR(64)"),
        &table,
        &schema,
    )
    .expect("SQL-file CREATE can preserve the VARCHAR default");
    assert!(
        ddl.contains("`id` VARCHAR(64) NOT NULL DEFAULT '2024-01-01'"),
        "{ddl}"
    );
}

#[test]
fn unregistered_sql_file_dialect_is_rejected() {
    let source: std::sync::Arc<dyn DatabaseDriver> =
        MockDriver::new("postgresql", Default::default());
    let target = super::super::model::SqlFileTarget {
        file_token: "token".into(),
        database_type: Some("not-a-registered-driver".into()),
        database: None,
        schema: None,
        encoding: None,
        compression: None,
    };
    let result = resolve_target_driver(source, &target);
    assert!(result.is_err(), "unknown dialect must fail");
    let error = result
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    assert!(error.contains("not registered"));
}

#[test]
fn target_scope_overrides_source_schema_for_mysql_dml_and_ddl() {
    let driver = datazen_driver_mysql::MysqlDriver::new(false);
    let mut job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "source_catalog".into(),
            schema: Some("source_schema".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: Some("mysql".into()),
            database: Some("target_catalog".into()),
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![],
        options: Default::default(),
    };
    job.sql_file_target
        .as_mut()
        .unwrap()
        .normalize_qualifiers()
        .unwrap();
    validate_target_scope_for_driver(&driver, job.sql_file_target.as_ref().unwrap()).unwrap();
    let table = TableInspectResult {
        source_table: "users".into(),
        target_table: "people".into(),
        status: super::super::model::TableMappingStatus::Matched,
        create_new: false,
        enabled: true,
        column_mappings: vec![ColumnMapping {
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
        source_row_count: None,
        recordset: None,
    };
    let mappings = active_column_mappings(&table.column_mappings);
    let insert =
        insert_sql(&driver, &job, &table, &mappings, &[Some(Value::Integer(1))]).unwrap();
    assert!(
        insert.contains("INSERT INTO `target_catalog`.`people`"),
        "{insert}"
    );
    assert!(!insert.contains("source_schema"), "{insert}");
    assert_eq!(
        target_table_ref(&driver, &job, "people"),
        "`target_catalog`.`people`"
    );
}

#[test]
fn target_scope_overrides_source_catalog_for_postgres_ddl() {
    let driver = datazen_driver_postgres::PostgresDriver::new();
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "source_catalog".into(),
            schema: Some("source_schema".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: Some("postgresql".into()),
            database: None,
            schema: Some("target_schema".into()),
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: vec![],
        options: Default::default(),
    };
    validate_target_scope_for_driver(&driver, job.sql_file_target.as_ref().unwrap()).unwrap();
    assert_eq!(
        target_table_ref(&driver, &job, "people"),
        "\"target_schema\".\"people\""
    );
    assert!(!target_table_ref(&driver, &job, "people").contains("source_schema"));
}

#[test]
fn sqlserver_target_relation_always_uses_database_schema_table_order() {
    assert_eq!(
        qualify_sqlserver_target_relation(Some("archive"), Some("sales"), "people"),
        "[archive].[sales].[people]"
    );
    assert_eq!(
        qualify_sqlserver_target_relation(Some("archive"), None, "people"),
        "[archive].[dbo].[people]"
    );
    assert_eq!(quote_sqlserver_ident("peo]ple"), "[peo]]ple]");
}

#[test]
fn target_scope_rejects_dotted_or_dialect_ambiguous_qualifiers() {
    let driver = datazen_driver_mysql::MysqlDriver::new(false);
    let dotted = super::super::model::SqlFileTarget {
        file_token: "token".into(),
        database_type: Some("mysql".into()),
        database: Some("tenant.public".into()),
        schema: None,
        encoding: None,
        compression: None,
    };
    assert!(dotted.validate_qualifiers().is_err());

    let schema = super::super::model::SqlFileTarget {
        file_token: "token".into(),
        database_type: Some("mysql".into()),
        database: None,
        schema: Some("public".into()),
        encoding: None,
        compression: None,
    };
    let error = validate_target_scope_for_driver(&driver, &schema).unwrap_err();
    assert!(error.to_string().contains("not a separate schema"));
}

#[test]
fn target_scope_rejects_unknown_driver_qualifiers_instead_of_dropping_them() {
    let target = super::super::model::SqlFileTarget {
        file_token: "token".into(),
        database_type: Some("oracle".into()),
        database: Some("catalog".into()),
        schema: None,
        encoding: None,
        compression: None,
    };
    let error = validate_target_scope_for_family("oracle", &target).unwrap_err();
    assert!(error.to_string().contains("does not advertise"));
}

#[test]
fn explicit_target_scope_rejects_custom_ddl_overrides() {
    let mut job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "source".into(),
            schema: Some("public".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: None,
            database: None,
            schema: Some("target".into()),
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: vec![TableMapping {
            source_table: "users".into(),
            target_table: "users".into(),
            create_new: true,
            enabled: true,
            column_mappings: Vec::new(),
            ddl_override: Some("CREATE TABLE users (id INTEGER)".into()),
            source_filter: None,
            recordset: None,
        }],
        options: Default::default(),
    };
    job.sql_file_target
        .as_mut()
        .unwrap()
        .normalize_qualifiers()
        .unwrap();
    let error = validate_target_dialect_job(&job).unwrap_err();
    assert!(error
        .to_string()
        .contains("explicit target database/schema"));
}

#[test]
fn sql_file_data_only_drop_create_is_rejected_before_export() {
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "s".into(),
            database: "source".into(),
            schema: None,
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "token".into(),
            database_type: Some("postgresql".into()),
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Data,
        write_mode: WriteMode::DropCreateInsert,
        tables: vec![],
        options: Default::default(),
    };

    let error = validate_target_dialect_job(&job).unwrap_err();
    assert!(error.to_string().contains("does not emit CREATE TABLE"));
    assert!(error.to_string().contains("Structure + Data"));
}

#[test]
fn atomic_writer_replaces_existing_destination_on_supported_platforms() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("out.sql");
    fs::write(&destination, "old").unwrap();
    let mut output = AtomicSqlFile::create(destination.clone()).unwrap();
    output.line("new").unwrap();
    assert_eq!(fs::read_to_string(&destination).unwrap(), "old");
    output.finish().unwrap();
    assert_eq!(fs::read_to_string(destination).unwrap(), "new\n");
}

#[test]
fn atomic_writer_drops_staging_without_touching_existing_destination() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("out.sql");
    fs::write(&destination, "old").unwrap();
    let mut output = AtomicSqlFile::create(destination.clone()).unwrap();
    output.line("partial").unwrap();
    drop(output);
    assert_eq!(fs::read_to_string(destination).unwrap(), "old");
}

#[test]
fn atomic_writer_emits_utf8_bom_when_requested() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("out.sql");
    let mut output =
        AtomicSqlFile::create_with_encoding(destination.clone(), SqlFileEncoding::Utf8Bom)
            .unwrap();
    output.line("SELECT 1;").unwrap();
    output.finish().unwrap();
    let bytes = fs::read(destination).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(bytes.ends_with(b"SELECT 1;\n"));
}

#[test]
fn atomic_writer_round_trips_utf16le_and_utf16be_text() {
    let dir = tempfile::tempdir().unwrap();
    let text = "SELECT '中文 😀';";
    for (name, encoding, marker) in [
        ("le.sql", SqlFileEncoding::Utf16Le, [0xFF, 0xFE]),
        ("be.sql", SqlFileEncoding::Utf16Be, [0xFE, 0xFF]),
    ] {
        let destination = dir.path().join(name);
        let mut output = AtomicSqlFile::create_with_format(
            destination.clone(),
            encoding,
            SqlFileCompression::None,
        )
        .unwrap();
        output.line(text).unwrap();
        output.finish().unwrap();
        let bytes = fs::read(destination).unwrap();
        assert_eq!(&bytes[..2], &marker);
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| match encoding {
                SqlFileEncoding::Utf16Le => u16::from_le_bytes([chunk[0], chunk[1]]),
                SqlFileEncoding::Utf16Be => u16::from_be_bytes([chunk[0], chunk[1]]),
                _ => 0,
            })
            .collect::<Vec<_>>();
        assert_eq!(String::from_utf16(&units).unwrap(), format!("{text}\n"));
    }
}

#[test]
fn atomic_writer_round_trips_gzip_without_touching_destination_until_finish() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("out.sql.gz");
    fs::write(&destination, b"old").unwrap();
    let mut output = AtomicSqlFile::create_with_format(
        destination.clone(),
        SqlFileEncoding::Utf8,
        SqlFileCompression::Gzip,
    )
    .unwrap();
    let statement = "INSERT INTO t VALUES ('O''Reilly', '中文 😀', X'00FF', 'AAE=', 12345678901234567890.123456789, '2026-09-22T12:34:56Z', '{\"emoji\":\"😀\",\"value\":42}');";
    output.line(statement).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"old");
    output.finish().unwrap();
    let compressed = fs::read(destination).unwrap();
    let mut decoder = GzDecoder::new(compressed.as_slice());
    let mut decoded = String::new();
    decoder.read_to_string(&mut decoded).unwrap();
    assert_eq!(decoded, format!("{statement}\n"));
}

#[test]
fn test_tester_atomic_writer_round_trips_utf16_bom_inside_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let text = "INSERT INTO t VALUES ('中文 😀', X'00FF', 12345678901234567890.123456789, '{\"ok\":true}');";
    for (name, encoding, marker) in [
        ("le.sql.gz", SqlFileEncoding::Utf16Le, [0xFF, 0xFE]),
        ("be.sql.gz", SqlFileEncoding::Utf16Be, [0xFE, 0xFF]),
    ] {
        let destination = dir.path().join(name);
        let mut output = AtomicSqlFile::create_with_format(
            destination.clone(),
            encoding,
            SqlFileCompression::Gzip,
        )
        .unwrap();
        output.line(text).unwrap();
        output.finish().unwrap();

        let compressed = fs::read(destination).unwrap();
        let mut decoder = GzDecoder::new(compressed.as_slice());
        let mut decoded = Vec::new();
        decoder.read_to_end(&mut decoded).unwrap();
        assert!(decoded.starts_with(&marker));
        let units = decoded[2..]
            .chunks_exact(2)
            .map(|chunk| match encoding {
                SqlFileEncoding::Utf16Le => u16::from_le_bytes([chunk[0], chunk[1]]),
                SqlFileEncoding::Utf16Be => u16::from_be_bytes([chunk[0], chunk[1]]),
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        assert_eq!(String::from_utf16(&units).unwrap(), format!("{text}\n"));
    }
}

fn structure_table(
    source: &str,
    target: &str,
    columns: &[(&str, &str)],
) -> (TableInspectResult, TableSchema) {
    let mappings = columns
        .iter()
        .map(|(source_column, target_column)| ColumnMapping {
            source_column: (*source_column).into(),
            target_column: (*target_column).into(),
            skip: false,
            target_native_type: None,
        })
        .collect::<Vec<_>>();
    let schema = TableSchema {
        table_name: source.into(),
        columns: columns
            .iter()
            .map(|(name, data_type)| ColumnSchema {
                name: (*name).into(),
                data_type: (*data_type).into(),
                nullable: *name != "id",
                default_value: None,
                comment: None,
                is_primary_key: *name == "id",
                is_auto_increment: false,
            })
            .collect(),
        primary_keys: vec!["id".into()],
        indexes: Vec::new(),
        foreign_keys: Vec::new(),
        check_constraints: Vec::new(),
        table_options: Default::default(),
    };
    let inspected = TableInspectResult {
        source_table: source.into(),
        target_table: target.into(),
        status: super::super::model::TableMappingStatus::CreateNew,
        create_new: true,
        enabled: true,
        column_mappings: mappings,
        source_columns: columns.iter().map(|(name, _)| (*name).into()).collect(),
        source_primary_keys: vec!["id".into()],
        target_columns: Vec::new(),
        source_column_types: HashMap::new(),
        target_column_types: HashMap::new(),
        incompatible_reason: None,
        source_row_count: None,
        recordset: None,
    };
    (inspected, schema)
}

#[test]
fn cross_dialect_sql_file_rejects_raw_defaults_only_for_selected_tables() {
    let (table, mut schema) = structure_table("orders", "orders_copy", &[("id", "integer")]);
    schema.columns[0].default_value = Some("tenant_sequence.next_value()".into());
    let schemas = HashMap::from([("orders".into(), schema)]);
    let source = datazen_driver_postgres::PostgresDriver::new();
    let target = datazen_driver_mysql::MysqlDriver::new(false);
    let adapter = PgSyncAdapter;

    let error = validate_target_ir(&adapter, &source, &target, &schemas, &[table.clone()])
        .expect_err("a source-only expression must fail before SQL-file publication");
    assert!(error.to_string().contains("default expression"));

    validate_target_ir(&adapter, &source, &target, &schemas, &[])
        .expect("an unselected source table must not block this export");
}

#[test]
fn structure_plan_orders_tables_then_indexes_then_foreign_keys_in_target_dialect() {
    let (parent, mut parent_schema) =
        structure_table("accounts", "accounts_copy", &[("id", "account_id")]);
    parent_schema.indexes.push(datazen_driver_api::IndexInfo {
        name: "accounts_name_idx".into(),
        columns: vec!["id".into()],
        is_unique: true,
        is_primary: false,
        index_type: "btree".into(),
    });
    let (child, mut child_schema) = structure_table(
        "invoices",
        "invoices_copy",
        &[("id", "invoice_id"), ("account_id", "account_ref")],
    );
    child_schema
        .foreign_keys
        .push(datazen_driver_api::ForeignKeyInfo {
            name: "invoice_account_fk".into(),
            columns: vec!["account_id".into()],
            referenced_table: "public.accounts".into(),
            referenced_columns: vec!["id".into()],
            on_update: "NO ACTION".into(),
            on_delete: "CASCADE".into(),
            deferrability: datazen_driver_api::ForeignKeyDeferrability::Unknown,
        });
    let mut schemas = HashMap::new();
    schemas.insert("accounts".into(), parent_schema);
    schemas.insert("invoices".into(), child_schema);
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "source".into(),
            database: "source_catalog".into(),
            schema: Some("public".into()),
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "opaque".into(),
            database_type: Some("mysql".into()),
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: vec![
            TableMapping {
                source_table: "invoices".into(),
                target_table: "invoices_copy".into(),
                create_new: true,
                enabled: true,
                column_mappings: vec![
                    ColumnMapping {
                        source_column: "id".into(),
                        target_column: "invoice_id".into(),
                        skip: false,
                        target_native_type: None,
                    },
                    ColumnMapping {
                        source_column: "account_id".into(),
                        target_column: "account_ref".into(),
                        skip: false,
                        target_native_type: None,
                    },
                ],
                ddl_override: None,
                source_filter: None,
                recordset: None,
            },
            TableMapping {
                source_table: "accounts".into(),
                target_table: "accounts_copy".into(),
                create_new: true,
                enabled: true,
                column_mappings: vec![ColumnMapping {
                    source_column: "id".into(),
                    target_column: "account_id".into(),
                    skip: false,
                    target_native_type: None,
                }],
                ddl_override: None,
                source_filter: None,
                recordset: None,
            },
        ],
        options: Default::default(),
    };
    let mut inspected = vec![child, parent];
    inspected[0].column_mappings = vec![
        ColumnMapping {
            source_column: "id".into(),
            target_column: "invoice_id".into(),
            skip: false,
            target_native_type: None,
        },
        ColumnMapping {
            source_column: "account_id".into(),
            target_column: "account_ref".into(),
            skip: false,
            target_native_type: None,
        },
    ];
    inspected[1].column_mappings = vec![ColumnMapping {
        source_column: "id".into(),
        target_column: "account_id".into(),
        skip: false,
        target_native_type: None,
    }];
    let source_adapter = PgSyncAdapter;
    let target_adapter = MysqlSyncAdapter { is_mariadb: false };
    let target_driver = datazen_driver_mysql::MysqlDriver::new(false);
    let plan = build_structure_plan(
        Some(&source_adapter),
        Some(&target_adapter),
        &target_driver,
        &job,
        &inspected,
        &schemas,
    )
    .unwrap();

    assert_eq!(plan.len(), 4);
    assert!(matches!(plan[0].kind, DdlPreviewKind::Table));
    assert!(plan[0].ddl.contains("`accounts_copy`"));
    assert!(matches!(plan[1].kind, DdlPreviewKind::Table));
    assert!(plan[1].ddl.contains("`invoices_copy`"));
    assert!(matches!(plan[2].kind, DdlPreviewKind::Index));
    assert!(matches!(plan[3].kind, DdlPreviewKind::ForeignKey));
    assert!(plan[3].ddl.contains("REFERENCES `accounts_copy`"));
    assert!(plan[3].ddl.contains("`account_ref`"));
    assert!(plan.iter().all(|item| !item.ddl.contains("source_catalog")));
    assert!(plan.iter().all(|item| !item.ddl.contains("`public`")));
    assert_eq!(plan[3].depends_on, vec!["accounts"]);
}

#[test]
fn structure_plan_fails_closed_for_unrepresentable_index_type() {
    let (table, mut schema) = structure_table("events", "events_copy", &[("id", "id")]);
    schema.indexes.push(datazen_driver_api::IndexInfo {
        name: "events_search_idx".into(),
        columns: vec!["id".into()],
        is_unique: false,
        is_primary: false,
        index_type: "gin".into(),
    });
    let mut schemas = HashMap::new();
    schemas.insert("events".into(), schema);
    let job = TransferJob {
        source: super::super::model::Endpoint {
            db_session_id: "source".into(),
            database: "source".into(),
            schema: None,
        },
        target: None,
        sql_file_target: Some(super::super::model::SqlFileTarget {
            file_token: "opaque".into(),
            database_type: Some("mysql".into()),
            database: None,
            schema: None,
            encoding: None,
            compression: None,
        }),
        mode: TransferMode::Structure,
        write_mode: WriteMode::Insert,
        tables: vec![TableMapping {
            source_table: "events".into(),
            target_table: "events_copy".into(),
            create_new: true,
            enabled: true,
            column_mappings: vec![ColumnMapping {
                source_column: "id".into(),
                target_column: "id".into(),
                skip: false,
                target_native_type: None,
            }],
            ddl_override: None,
            source_filter: None,
            recordset: None,
        }],
        options: Default::default(),
    };
    let source_adapter = PgSyncAdapter;
    let target_adapter = MysqlSyncAdapter { is_mariadb: false };
    let target_driver = datazen_driver_mysql::MysqlDriver::new(false);
    let error = build_structure_plan(
        Some(&source_adapter),
        Some(&target_adapter),
        &target_driver,
        &job,
        &[table],
        &schemas,
    )
    .expect_err("GIN must not be silently emitted as a MySQL index");
    assert!(error.to_string().contains("cannot represent index type"));
}
