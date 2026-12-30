#![cfg(feature = "test-retained-main-plan")]

use datazen_driver_api::{
    sqlite_retained_main::{
        SqliteRetainedCount, SqliteRetainedMainPlan, SqliteRetainedPageSize,
        SqliteRetainedPlanError,
    },
    ConnectionConfig, DatabaseDriver, DriverError, Value,
};
use datazen_driver_sqlite::{
    SqliteDriver, SqliteRetainedMainRead, SqliteRetainedTemporalCell,
    SqliteRetainedTemporalDeclaration,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

const TABLE: &str = "main.表\"key";
const OFFSET: &str = "2026-01-15T00:15:00.123456789+02:00";
const NAIVE: &str = "2030-08-01T02:03:04";
const NEAR_INVALID: &str = "2030-02-29T02:03:04Z";
const PROJECTED: [&str; 6] = ["PK\"id", "d.ts", "t\"s", "text", "day", "lookalike"];

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config(path: &std::path::Path) -> ConnectionConfig {
    serde_json::from_value(serde_json::json!({
        "id": "fixture", "name": "fixture", "databaseType": "sqlite", "database": path,
    }))
    .unwrap()
}

fn plan(
    table: &str,
    projection: &[&str],
    count: SqliteRetainedCount,
    size: SqliteRetainedPageSize,
) -> SqliteRetainedMainPlan {
    SqliteRetainedMainPlan::new(
        table.into(),
        projection.iter().map(|&c| c.into()).collect(),
        "pk\"ID".into(),
        size,
        count,
    )
    .unwrap()
}

#[tokio::test]
async fn owned_first_page_uses_one_qualified_source_and_keeps_typed_values() {
    assert_eq!(
        SqliteRetainedMainPlan::new(
            TABLE.into(),
            vec!["a".into(), "A".into()],
            "a".into(),
            SqliteRetainedPageSize::Rows25,
            SqliteRetainedCount::Exact
        ),
        Err(SqliteRetainedPlanError::DuplicateColumn)
    );
    assert_eq!(
        SqliteRetainedMainPlan::new(
            TABLE.into(),
            vec!["pk\0".into()],
            "pk\0".into(),
            SqliteRetainedPageSize::Rows25,
            SqliteRetainedCount::Exact
        ),
        Err(SqliteRetainedPlanError::InvalidIdentifier)
    );
    let tmp = Scratch(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    std::fs::create_dir(&tmp.0).unwrap();
    let path = tmp.0.join("retained.sqlite");
    std::fs::File::create_new(&path).unwrap();
    let driver = datazen_driver_sqlite::factory().create();
    let writer = driver.connect(&config(&path)).await.unwrap();
    driver
        .execute(
            &writer,
            r#"CREATE TABLE "main"."main.表""key" (
        "PK""id" INTEGER PRIMARY KEY, "d.ts" datetime, "t""s" " TIMESTAMP ", text TEXT,
        day DATE, lookalike DATETIME(3))"#,
        )
        .await
        .unwrap();
    driver
        .execute(
            &writer,
            r#"CREATE TABLE main."z" ("PK""id" INTEGER, aid INTEGER, PRIMARY KEY ("PK""id", aid))"#,
        )
        .await
        .unwrap();
    driver
        .execute(&writer, r#"CREATE VIEW main."report" AS SELECT 1 AS id"#)
        .await
        .unwrap();
    driver
        .execute(
            &writer,
            r#"CREATE VIRTUAL TABLE main."search" USING fts5(body)"#,
        )
        .await
        .unwrap();
    driver
        .execute(
            &writer,
            &format!(
                r#"INSERT INTO "main"."main.表""key" VALUES
        (5,'{NEAR_INVALID}','{OFFSET}',NULL,NULL,NULL),
        (4,'{NAIVE}','',CAST(X'80' AS TEXT),NULL,NULL),
        (3,NULL,NULL,NULL,NULL,NULL),
        (2,CAST('{OFFSET}' AS BLOB),1768436100,'{OFFSET}',NULL,NULL),
        (1,'{OFFSET}','{OFFSET}','{OFFSET}','{OFFSET}','{OFFSET}')"#
            ),
        )
        .await
        .unwrap();
    driver.execute(&writer, r#"INSERT INTO "main"."main.表""key" ("PK""id")
        SELECT value FROM json_each('[31,30,29,28,27,26,25,24,23,22,21,20,19,18,17,16,15,14,13,12,11,10,9,8,7,6]')"#).await.unwrap();
    assert!(SqliteRetainedMainRead::begin(&driver, &writer, TABLE)
        .await
        .is_err());
    driver.disconnect(writer).await.unwrap();
    let initial = std::fs::read(&path).unwrap();

    let cfg = ConnectionConfig {
        read_only: true,
        ..config(&path)
    };
    // Each independent predicate gets a freshly attached idle fixture pool.
    // Rollback releases SQLx's socket asynchronously, and production retained
    // admission intentionally never waits for or retries a busy pool.
    let reader = driver.connect(&cfg).await.unwrap();
    let lookalike: Arc<dyn DatabaseDriver> = Arc::new(SqliteDriver::new());
    assert!(matches!(
        SqliteRetainedMainRead::begin(&lookalike, &reader, TABLE).await,
        Err(DriverError::NotSupported(_))
    ));
    driver.disconnect(reader).await.unwrap();
    for rejected in ["report", "search", "search_data", "MAIN.表\"key"] {
        let reader = driver.connect(&cfg).await.unwrap();
        assert!(
            matches!(
                SqliteRetainedMainRead::begin(&driver, &reader, rejected).await,
                Err(DriverError::NotSupported(_))
            ),
            "should refuse {rejected}"
        );
        driver.disconnect(reader).await.unwrap();
    }
    let reader = driver.connect(&cfg).await.unwrap();
    let mut composite = SqliteRetainedMainRead::begin(&driver, &reader, "z")
        .await
        .unwrap();
    assert!(composite
        .read_first_page(&plan(
            "z",
            &["PK\"id", "aid"],
            SqliteRetainedCount::None,
            SqliteRetainedPageSize::Rows25
        ))
        .await
        .is_err());
    composite.rollback().await.unwrap();
    driver.disconnect(reader).await.unwrap();

    let reader = driver.connect(&cfg).await.unwrap();
    let mut read = SqliteRetainedMainRead::begin(&driver, &reader, TABLE)
        .await
        .unwrap();
    assert_eq!(read.schema().table_name, TABLE);
    assert!(
        tokio::time::timeout(Duration::from_millis(30), driver.query(&reader, "SELECT 1"))
            .await
            .is_err(),
        "the actual one-connection live pool must be leased exclusively"
    );
    let mut wrong_order = PROJECTED;
    wrong_order.swap(1, 2);
    assert!(read
        .read_first_page(&plan(
            TABLE,
            &wrong_order,
            SqliteRetainedCount::Exact,
            SqliteRetainedPageSize::Rows25
        ))
        .await
        .is_err());
    assert!(read
        .read_first_page(&plan(
            "z",
            &PROJECTED,
            SqliteRetainedCount::Exact,
            SqliteRetainedPageSize::Rows25
        ))
        .await
        .is_err());
    let exact = plan(
        TABLE,
        &PROJECTED,
        SqliteRetainedCount::Exact,
        SqliteRetainedPageSize::Rows25,
    );
    let statements = exact.statements();
    assert_eq!(
        statements.data_sql,
        r#"SELECT "PK""id", "d.ts", "t""s", "text", "day", "lookalike" FROM "main"."main.表""key" ORDER BY "PK""id" ASC LIMIT 25 OFFSET 0"#
    );
    assert_eq!(
        statements.count_sql.as_deref(),
        Some(statements.exact_count_sql.as_str())
    );

    let result = read.read_first_page(&exact).await.unwrap();
    assert_eq!(result.exact_total, Some(31));
    assert_eq!(
        result
            .page
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        PROJECTED
    );
    assert_eq!(result.page.rows.len(), 25);
    for (i, row) in result.page.rows.iter().enumerate() {
        assert_eq!(row[0], Some(Value::Integer(i as i64 + 1)));
    }
    assert_eq!(
        result.temporal,
        [
            SqliteRetainedTemporalCell {
                row: 0,
                column: 1,
                declaration: SqliteRetainedTemporalDeclaration::DateTime
            },
            SqliteRetainedTemporalCell {
                row: 0,
                column: 2,
                declaration: SqliteRetainedTemporalDeclaration::Timestamp
            },
            SqliteRetainedTemporalCell {
                row: 3,
                column: 1,
                declaration: SqliteRetainedTemporalDeclaration::DateTime
            },
            SqliteRetainedTemporalCell {
                row: 3,
                column: 2,
                declaration: SqliteRetainedTemporalDeclaration::Timestamp
            },
            SqliteRetainedTemporalCell {
                row: 4,
                column: 1,
                declaration: SqliteRetainedTemporalDeclaration::DateTime
            },
            SqliteRetainedTemporalCell {
                row: 4,
                column: 2,
                declaration: SqliteRetainedTemporalDeclaration::Timestamp
            },
        ]
    );
    for cell in &result.page.rows[0][1..] {
        assert!(matches!(cell, Some(Value::String(s)) if s.as_bytes() == OFFSET.as_bytes()));
    }
    // A runtime BLOB stays binary even in a DATETIME column. Malformed
    // UTF-8 in a TEXT cell is undecodable, distinct from a verified SQL NULL.
    assert_eq!(
        result.page.rows[1][1],
        Some(Value::Bytes(OFFSET.as_bytes().to_vec()))
    );
    assert_eq!(result.page.rows[3][3], None);
    assert!(!result.verified_sql_nulls[3][3]);
    assert_eq!(result.page.rows[1][2], Some(Value::Integer(1768436100)));
    assert!(!result.verified_sql_nulls[1][1]);
    assert_eq!(result.page.rows[2][1], Some(Value::Null));
    assert!(result.verified_sql_nulls[2][1]);
    assert_eq!(result.page.rows[2][2], Some(Value::Null));
    assert!(result.verified_sql_nulls[2][2]);
    assert_eq!(result.page.rows[3][1], Some(Value::String(NAIVE.into())));
    assert_eq!(result.page.rows[3][2], Some(Value::String(String::new())));
    assert_eq!(
        result.page.rows[4][1],
        Some(Value::String(NEAR_INVALID.into()))
    );
    assert_eq!(result.page.rows[4][2], Some(Value::String(OFFSET.into())));
    assert!(!result.verified_sql_nulls[3][1]);
    assert!(!result.verified_sql_nulls[3][2]);
    assert!(
        read.read_first_page(&exact).await.is_err(),
        "one attempt only"
    );
    read.rollback().await.unwrap();
    assert!(driver.query(&reader, "SELECT 1").await.is_ok());
    driver.disconnect(reader).await.unwrap();

    let reader = driver.connect(&cfg).await.unwrap();
    let mut read = SqliteRetainedMainRead::begin(&driver, &reader, TABLE)
        .await
        .unwrap();
    let skip = plan(
        TABLE,
        &PROJECTED,
        SqliteRetainedCount::None,
        SqliteRetainedPageSize::Rows50,
    );
    assert_eq!(skip.statements().count_sql, None);
    let result = read.read_first_page(&skip).await.unwrap();
    assert_eq!(result.exact_total, None);
    assert_eq!(result.page.rows.len(), 31);
    read.rollback().await.unwrap();
    driver.disconnect(reader).await.unwrap();
    assert_eq!(std::fs::read(path).unwrap(), initial);
}
