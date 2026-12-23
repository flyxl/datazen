//! Live commit status from the driver. The test runner supplies isolated PostgreSQL databases.

use datazen_driver_api::{ConnectionConfig, DatabaseDriver, TransactionReceiptStatus};
use datazen_driver_postgres::PostgresDriver;

#[tokio::test]
async fn transfer_receipts_distinguish_committed_and_aborted_transactions() {
    use TransactionReceiptStatus::*;
    let Ok(host) = std::env::var("TEST_PG_HOST") else {
        eprintln!("Skipping live transaction receipt test: TEST_PG_HOST is unset");
        return;
    };
    let config = serde_json::from_value::<ConnectionConfig>(serde_json::json!({
        "id": "transfer-receipt-fixture",
        "name": "Transfer receipt fixture",
        "databaseType": "postgresql",
        "host": host,
        "port": std::env::var("TEST_PG_PORT").unwrap().parse::<u16>().unwrap(),
        "username": std::env::var("TEST_PG_USER").unwrap(),
        "database": std::env::var("TEST_PG_DATABASE").unwrap(),
        "maxPoolSize": 1
    }))
    .unwrap();
    let driver = PostgresDriver::new();
    let writer = driver.connect(&config).await.unwrap();
    let reader = driver
        .connect(&ConnectionConfig {
            read_only: true,
            ..config.clone()
        })
        .await
        .unwrap();
    let other = driver
        .connect(&ConnectionConfig {
            database: Some(std::env::var("TEST_PG_SECOND_DATABASE").unwrap()),
            read_only: true,
            ..config
        })
        .await
        .unwrap();

    let tx = driver.begin_transaction(&writer).await.unwrap();
    assert_eq!(driver.capture_transaction_receipt(&tx).await.unwrap(), None);
    driver
        .execute(
            &writer,
            "CREATE TEMP TABLE transfer_receipt_fixture(id integer)",
        )
        .await
        .unwrap();
    driver
        .execute(&writer, "INSERT INTO transfer_receipt_fixture VALUES (1)")
        .await
        .unwrap();
    let committed = driver
        .capture_transaction_receipt(&tx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        driver
            .inspect_transaction_receipt(&reader, &committed)
            .await
            .unwrap(),
        InProgress
    );
    driver.commit(tx).await.unwrap();
    assert_eq!(
        driver
            .inspect_transaction_receipt(&reader, &committed)
            .await
            .unwrap(),
        Committed
    );
    assert_eq!(
        driver
            .inspect_transaction_receipt(&other, &committed)
            .await
            .unwrap(),
        Unavailable
    );

    let tx = driver.begin_transaction(&writer).await.unwrap();
    driver
        .execute(&writer, "INSERT INTO transfer_receipt_fixture VALUES (2)")
        .await
        .unwrap();
    let aborted = driver
        .capture_transaction_receipt(&tx)
        .await
        .unwrap()
        .unwrap();
    driver.rollback(tx).await.unwrap();
    assert_eq!(
        driver
            .inspect_transaction_receipt(&reader, &aborted)
            .await
            .unwrap(),
        Aborted
    );
    assert_eq!(
        driver
            .inspect_transaction_receipt(&reader, "invalid")
            .await
            .unwrap(),
        Unavailable
    );
    driver.disconnect(other).await.unwrap();
    driver.disconnect(reader).await.unwrap();
    driver.disconnect(writer).await.unwrap();
}
