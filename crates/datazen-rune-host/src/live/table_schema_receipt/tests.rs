use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_driver_api::{ColumnSchema, TableInfo, TableOptions, TableType};

#[test]
fn stale_read_owner_or_ambiguous_schema_cannot_warm_the_structure_cache() {
    let scratch = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(scratch.path(), "live.db", true);
    let admitted = QueuedSqlAdmission::capture(&host.session);
    let target_info = TableInfo {
        name: "schema_receipt_fixture".into(),
        schema: Some("alpha".into()),
        table_type: TableType::Table,
        row_count: None,
    };
    let (owner, target) = {
        let mut live = host.session.lock().unwrap();
        live.table_targets.remember("main", &target_info);
        let target = live.table_targets.resolve(&target_info.name).unwrap();
        let owner = Page {
            connection: live.connection.clone().unwrap(),
            session: live.generation,
            generation: 2,
            table: target_info.name.clone(),
            bound: None,
        };
        (owner, target)
    };
    let mut metadata = TableSchema {
        table_name: owner.table.clone(),
        columns: vec![ColumnSchema {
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
        table_options: TableOptions::default(),
    };
    let fresh_cache = Mutex::new(HashMap::new());
    let stale = Page {
        session: owner.session + 1,
        ..owner.clone()
    };
    let wrong_schema = TableTarget {
        database: target.database.clone(),
        schema: Some("beta".into()),
    };
    assert!(warm(
        &host.session,
        &fresh_cache,
        &admitted,
        &stale,
        &target,
        metadata.clone()
    )
    .is_err());
    assert!(warm(
        &host.session,
        &fresh_cache,
        &admitted,
        &owner,
        &wrong_schema,
        metadata.clone()
    )
    .is_err());
    assert!(fresh_cache.lock().unwrap().is_empty());
    warm(
        &host.session,
        &fresh_cache,
        &admitted,
        &owner,
        &target,
        metadata.clone(),
    )
    .unwrap();
    assert_eq!(
        fresh_cache.lock().unwrap()[&owner.table].primary_keys,
        ["id"]
    );

    let mut successor = target_info;
    successor.schema = Some("beta".into());
    host.session
        .lock()
        .unwrap()
        .table_targets
        .remember("main", &successor);
    metadata.primary_keys = vec!["WRONG".into()];
    assert!(warm(
        &host.session,
        &fresh_cache,
        &admitted,
        &owner,
        &target,
        metadata
    )
    .is_err());
    assert_eq!(
        fresh_cache.lock().unwrap()[&owner.table].primary_keys,
        ["id"]
    );
}
