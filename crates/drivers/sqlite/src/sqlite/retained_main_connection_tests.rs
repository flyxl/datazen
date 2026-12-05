use super::*;
use datazen_driver_api::schema_objects::quote_ident;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const TABLE: &str = "main.表\"'); --";
const DEADLINE: Duration = Duration::from_secs(2);

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn fixture() -> (Scratch, Arc<SqliteDriver>, Arc<dyn DatabaseDriver>,
                       ConnectionHandle, sqlx::SqlitePool, Arc<AtomicUsize>) {
    let scratch = Scratch(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    std::fs::create_dir(&scratch.0).unwrap();
    let path = scratch.0.join("retained.sqlite");
    let options = SqliteConnectOptions::new().filename(&path);
    let seed = SqlitePoolOptions::new().max_connections(1)
        .connect_with(options.clone().create_if_missing(true)).await.unwrap();
    // A real schema object with the pragma's name must not intercept the check.
    for sql in [
        format!("CREATE TABLE main.{} (id INTEGER PRIMARY KEY)", quote_ident("sqlite", TABLE)),
        "CREATE TABLE main.pragma_table_list (id INTEGER)".into(),
        "CREATE VIEW main.report AS SELECT 1 AS id".into(),
        "CREATE VIRTUAL TABLE main.search USING fts5(body)".into(),
    ] {
        sqlx::query(&sql).execute(&seed).await.unwrap();
    }
    seed.close().await;

    // Use a real SQLx pool with a deterministic empty idle queue and count
    // every physical open. The fixture alone omits background replenishment.
    let opens = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&opens);
    let pool = SqlitePoolOptions::new().max_connections(1).min_connections(0)
        .after_connect(move |_, _| {
            count.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(()) })
        })
        .connect_lazy_with(options.read_only(true));
    let sqlite = crate::SqliteFactory.driver();
    let driver: Arc<dyn DatabaseDriver> = sqlite.clone();
    let id = uuid::Uuid::new_v4().to_string();
    let handle = ConnectionHandle { id: id.clone(), pool_id: id.clone() };
    sqlite.pools.write().await.insert(id, pool.clone());
    (scratch, sqlite, driver, handle, pool, opens)
}

async fn wait_idle(pool: &sqlx::SqlitePool) {
    tokio::time::timeout(DEADLINE, async {
        while pool.num_idle() != 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }).await.unwrap();
}

#[tokio::test]
async fn empty_and_busy_retained_admission_never_open_or_wait_for_a_replacement() {
    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let check = || async {
        let result = tokio::time::timeout(DEADLINE, begin_exact_main_readonly(&driver, &handle, TABLE))
            .await.expect("retained admission cannot wait for the pool");
        assert!(matches!(result, Err(DriverError::PoolExhausted)));
    };

    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 0, "empty pool was not reopened");
    assert_eq!(pool.size(), 0);

    // Only an ordinary SQLx acquire may open the connection.
    let connection = pool.acquire().await.unwrap();
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 1, "busy pool did not open again");

    // Now simulate loss of the only physical connection after use.
    connection.close().await.unwrap();
    check().await;
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    assert_eq!(pool.size(), 0);
    driver.disconnect(handle).await.unwrap();
}

#[tokio::test]
async fn named_pragma_checks_literal_main_and_borrows_the_actual_idle_connection() {
    let (_scratch, _sqlite, driver, handle, pool, opens) = fixture().await;
    let mut connection = pool.acquire().await.unwrap();
    sqlx::query(&format!("CREATE TEMP TABLE {} (id INTEGER, other TEXT)", quote_ident("sqlite", TABLE)))
        .execute(&mut *connection).await.unwrap();
    sqlx::query("CREATE TEMP TABLE temp_only (value INTEGER)")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO temp.temp_only VALUES (42)")
        .execute(&mut *connection).await.unwrap();
    drop(connection);
    wait_idle(&pool).await;

    let (_, mut tx) = begin_exact_main_readonly(&driver, &handle, TABLE).await.unwrap();
    // TEMP belongs to this exact SQLite connection, not to the file or pool.
    let marker: i64 = sqlx::query_scalar("SELECT value FROM temp.temp_only")
        .fetch_one(&mut *tx).await.unwrap();
    assert_eq!(marker, 42);
    assert_eq!(pool.num_idle(), 0);
    tx.rollback().await.unwrap();

    for table in ["temp_only", "MAIN.表\"'); --", "report", "search", "search_data", "missing"] {
        // SQLx returns a dropped borrowed socket asynchronously. Test readiness,
        // not retries of the retained path.
        wait_idle(&pool).await;
        assert!(matches!(begin_exact_main_readonly(&driver, &handle, table).await,
            Err(DriverError::NotSupported(_))), "should refuse {table}");
    }
    assert_eq!(opens.load(Ordering::Relaxed), 1);
    driver.disconnect(handle).await.unwrap();
}
