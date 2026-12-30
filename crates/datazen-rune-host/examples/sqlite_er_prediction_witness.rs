//! Standalone integration witness; runs through the public Native adapter.
//! cargo run --locked -p datazen-rune-host --example sqlite_er_prediction_witness
use datazen_ui_api::ports::{ConnectionPort, SchemaPort};
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use datazen::connection::{ConnectionRepository, ConnectionScope};
use datazen_driver_api::ConnectionConfig;
use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui_api::native_er_catalog::{Error, PredictionIndex, PredictionMetadata, Request};
use datazen_ui_api::{from_verified_catalog, AdapterDelivery, AdapterJob, DesktopAdapter};
use serde_json::json;

fn config(path: &Path, id: &str, read_only: bool) -> ConnectionConfig {
    serde_json::from_value(json!({
        "id": id, "name": id, "databaseType": "sqlite", "database": path,
        "readOnly": read_only
    }))
    .unwrap()
}

async fn seed(path: &Path, statements: &[&str]) {
    fs::File::create(path).unwrap();
    let driver = datazen_driver_bundle::file::driver();
    let handle = driver.connect(&config(path, "seed", false)).await.unwrap();
    for sql in statements {
        driver.execute(&handle, sql).await.unwrap();
    }
    driver.disconnect(handle).await.unwrap();
}

fn open(adapter: &mut LiveAdapter, generation: u32, id: &str) {
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation,
        id: id.into()
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for event in adapter.poll_jobs() {
            if let AdapterDelivery::ConnectionOpened { catalog, .. } = event {
                catalog.unwrap();
                return;
            }
        }
        assert!(Instant::now() < deadline, "connection did not open");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn main() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("source.sqlite");
    let decoy = temp.path().join("decoy.sqlite");
    let repository =
        Arc::new(FileConnectionRepository::open(&temp.path().join("connections.json")).unwrap());
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        seed(&db, &[
            "CREATE TABLE parent(id INTEGER, tenant INTEGER, PRIMARY KEY(tenant,id))",
            "CREATE TABLE child(b INTEGER NOT NULL, a INTEGER, FOREIGN KEY (b,a) REFERENCES Parent)",
            "CREATE UNIQUE INDEX child_composite ON child(a,b)",
            "CREATE UNIQUE INDEX child_partial ON child(a) WHERE b > 0",
            "CREATE INDEX child_expression ON child(b,abs(a))",
        ]).await;
        seed(&decoy, &[
            "CREATE TABLE parent(decoy INTEGER)",
            "CREATE TABLE child(decoy INTEGER, hidden INTEGER GENERATED ALWAYS AS (decoy+1))",
        ]).await;
        let scope = ConnectionScope::new("desktop");
        repository.save(&scope, config(&db, "source", true)).await.unwrap();
        repository.save(&scope, config(&decoy, "decoy", true)).await.unwrap();
    });

    let initial = [fs::read(&db).unwrap(), fs::read(&decoy).unwrap()];
    let mut adapter = LiveAdapter::with_data_dir(repository, temp.path());
    open(&mut adapter, 1, "source");
    let request = Request {
        attachment: adapter.native_navigator_objects_attachment().unwrap(),
        epoch: 7,
        database: "main".into(),
        display_schema: "main".into(),
        tables: vec!["child".into(), "parent".into()],
    };
    let mut tampered = request.clone();
    tampered.attachment.attachment_token.push('x');
    assert!(matches!(
        adapter.begin_native_er_catalog(tampered),
        Err(Error::Stale)
    ));
    let reply = adapter
        .begin_native_er_catalog(request.clone())
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    assert_eq!(reply.request, request);
    let tables = reply.result.as_ref().unwrap();
    assert_eq!(tables.len(), 2);
    let child = &tables[0];
    let parent = &tables[1];
    assert_eq!(
        (
            &*child.relation.database,
            child.relation.schema.as_deref(),
            &*child.relation.table
        ),
        ("main", None, "child")
    );
    assert_eq!(parent.primary_keys, ["tenant", "id"]);
    let PredictionMetadata::Complete { nullable, indexes } = &child.prediction else {
        panic!("incomplete child");
    };
    assert_eq!(nullable.get("b"), Some(&false));
    assert_eq!(nullable.get("a"), Some(&true));
    assert_eq!(nullable.get("missing"), None);
    assert_eq!(
        indexes.as_slice(),
        &[PredictionIndex {
            name: "child_composite".into(),
            unique: true,
            columns: vec!["a".into(), "b".into()]
        }]
    );
    assert!(
        matches!(&parent.prediction, PredictionMetadata::Complete { indexes, .. } if indexes.len() == 1)
    );
    let tables = from_verified_catalog(&request, None, &reply).unwrap();
    let fk = &tables[0].declared_foreign_keys[0];
    assert_eq!(fk.referenced_table, tables[1].id);
    assert_eq!(fk.columns, ["b", "a"]);
    assert_eq!(fk.referenced_columns, ["tenant", "id"]);

    open(&mut adapter, 2, "decoy");
    assert!(matches!(
        adapter.begin_native_er_catalog(request.clone()),
        Err(Error::Stale)
    ));
    let decoy_request = Request {
        attachment: adapter.native_navigator_objects_attachment().unwrap(),
        ..request.clone()
    };
    let decoy_reply = adapter
        .begin_native_er_catalog(decoy_request.clone())
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    let decoy_tables = decoy_reply.result.as_ref().unwrap();
    assert_eq!(decoy_tables[0].columns[0].name, "decoy");
    assert_eq!(decoy_tables[0].prediction, PredictionMetadata::Incomplete);
    assert!(matches!(&decoy_tables[1].prediction,
        PredictionMetadata::Complete { indexes, .. } if indexes.is_empty()));
    assert!(from_verified_catalog(&decoy_request, None, &decoy_reply).is_none());
    open(&mut adapter, 3, "source");
    assert!(matches!(
        adapter.begin_native_er_catalog(request),
        Err(Error::Stale)
    ));
    assert_eq!([fs::read(db).unwrap(), fs::read(decoy).unwrap()], initial);
    println!("PASS: owner-scoped SQLite ER metadata, qualified FK conversion and read-only bytes");
}
