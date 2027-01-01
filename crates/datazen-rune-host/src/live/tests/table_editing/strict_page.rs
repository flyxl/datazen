//! Real read -> typed page proof -> the existing preview/commit worker ->
//! independently read the fixture. These are not UI gesture tests.
use super::*;
use datazen_ui_api::{CellEditBatch, CellEditPreview, NativeTablePage, RowEdit};

fn read(adapter: &mut LiveAdapter, table: &str, generation: u32) -> NativeTablePage {
    assert!(adapter.begin_job(AdapterJob::ReadTable {
        generation,
        table: table.to_owned(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: Vec::new(),
    }));
    poll_native_read(adapter).expect("actual scoped page")
}

fn copied_batch(read: &NativeTablePage) -> CellEditBatch {
    let page = &read.page;
    let tenant = page
        .columns
        .iter()
        .position(|name| name == "tenant")
        .unwrap();
    let note = page.columns.iter().position(|name| name == "note").unwrap();
    let rows = ["a", "b"]
        .into_iter()
        .map(|wanted| {
            let index = page
                .rows
                .iter()
                .position(|row| row[tenant] == wanted)
                .unwrap();
            let row = &page.rows[index];
            let identity = page
                .primary_key
                .iter()
                .map(|name| {
                    let raw = page
                        .columns
                        .iter()
                        .position(|column| column == name)
                        .unwrap();
                    (name.clone(), row[raw].clone())
                })
                .collect();
            RowEdit {
                index: index as u32,
                identity,
                changes: vec![(
                    "note".into(),
                    (wanted == "a").then(|| row[note].clone()),
                    Some("copied".into()),
                )],
                delete_originals: None,
                binary_changes: Vec::new(),
            }
        })
        .collect();
    CellEditBatch {
        table: page.table.clone(),
        page: page.page,
        page_size: page.page_size,
        sort: page.sort.clone(),
        filter: page.filter.clone(),
        rows,
        requires_typed_page: true,
    }
}

fn opened(dir: &std::path::Path, config: datazen_driver_api::ConnectionConfig) -> LiveAdapter {
    let store = dir.join("connections.json");
    save_connection(&store, config);
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&store).unwrap()),
        dir,
    );
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 1,
        id: "strict-page".into(),
    }));
    poll_open(&mut adapter).expect("isolated actual connection opens");
    adapter
}

fn commit(adapter: &mut LiveAdapter, generation: u32, batch: CellEditBatch) -> Result<u32, String> {
    assert!(adapter.begin_job(AdapterJob::CommitCells { generation, batch }));
    poll_commit(adapter)
}

fn preview(
    adapter: &mut LiveAdapter,
    generation: u32,
    nonce: u32,
    batch: CellEditBatch,
) -> Result<CellEditPreview, String> {
    assert!(adapter.begin_job(AdapterJob::PreviewCells {
        generation,
        nonce,
        batch
    }));
    for _ in 0..300 {
        for delivery in adapter.poll_jobs() {
            if let AdapterDelivery::CellPreviewRead {
                nonce: actual,
                result,
            } = delivery
            {
                assert_eq!(actual, nonce);
                return result;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("strict preview did not deliver");
}

#[test]
fn sqlite_exact_copied_batch_checks_composite_large_key_current_page_and_all_members() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("strict.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE copied(id INTEGER NOT NULL, tenant TEXT NOT NULL, note TEXT, PRIMARY KEY(id,tenant));
         INSERT INTO copied VALUES(9223372036854775807,'a','old'),(9223372036854775807,'b',NULL),(9223372036854775807,'c','control');",
    ).unwrap();
    let snapshot = || {
        db.prepare("SELECT id,tenant,note FROM copied ORDER BY tenant")
            .unwrap()
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let original = snapshot();
    let mut adapter = opened(
        root.path(),
        sqlite_config("strict-page", Some(path.to_string_lossy().into_owned())),
    );
    let page = read(&mut adapter, "copied", 2);
    assert!(page.primitive_identity_proven);
    assert_eq!(page.page.primary_key.len(), 2);
    let batch = copied_batch(&page);

    assert!(preview(&mut adapter, 99, 9, batch.clone()).is_err());
    assert!(commit(&mut adapter, 99, batch.clone()).is_err());
    assert_eq!(snapshot(), original);

    let mut invalid = batch.clone();
    invalid.rows[1].changes[0].1 = Some("not original".into());
    assert!(commit(&mut adapter, 2, invalid).is_err());
    assert_eq!(
        snapshot(),
        original,
        "one stale selected member must not commit its sibling"
    );

    let mut wrong = batch.clone();
    wrong.rows[1].identity = wrong.rows[0].identity.clone();
    assert!(commit(&mut adapter, 2, wrong).is_err());
    assert_eq!(snapshot(), original);

    let mut duplicate = batch.clone();
    duplicate.rows[1] = duplicate.rows[0].clone();
    assert!(commit(&mut adapter, 2, duplicate).is_err());
    assert_eq!(snapshot(), original);

    let mut mixed = batch.clone();
    mixed.rows[1].changes.clear();
    mixed.rows[1].delete_originals = Some(vec![("note".into(), None)]);
    assert!(commit(&mut adapter, 2, mixed).is_err());
    assert_eq!(snapshot(), original);

    let old = preview(&mut adapter, 2, 10, batch.clone()).unwrap();
    assert_eq!(old.updates.len(), 2);
    assert_eq!(snapshot(), original, "real Preview is not a write");
    let reread = read(&mut adapter, "copied", 3);
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 3,
        batch: copied_batch(&reread),
        review: old.review.clone(),
    }));
    assert!(
        poll_commit(&mut adapter).is_err(),
        "same attachment, different read generation"
    );
    assert_eq!(snapshot(), original);
    assert!(adapter.begin_job(AdapterJob::OpenConnection {
        generation: 4,
        id: "strict-page".into()
    }));
    poll_open(&mut adapter).unwrap();
    assert!(
        commit(&mut adapter, 2, batch.clone()).is_err(),
        "old physical receipt cannot write after reopen"
    );
    assert_eq!(snapshot(), original);
    let fresh = read(&mut adapter, "copied", 5);
    let batch = copied_batch(&fresh);
    let review = preview(&mut adapter, 5, 11, batch.clone()).unwrap().review;
    assert_ne!(review.fingerprint, old.review.fingerprint);
    assert!(adapter.begin_job(AdapterJob::CommitReviewedCells {
        generation: 5,
        batch,
        review,
    }));
    assert_eq!(poll_commit(&mut adapter).unwrap(), 2);
    assert_eq!(
        snapshot(),
        vec![
            (i64::MAX, "a".into(), Some("copied".into())),
            (i64::MAX, "b".into(), Some("copied".into())),
            (i64::MAX, "c".into(), Some("control".into())),
        ]
    );
}

/// Opt-in actual PostgreSQL; the runner creates a fresh private loopback
/// cluster and marker. No arbitrary configured database may be written.
#[test]
#[ignore = "requires fresh DATAZEN_PG_FIXTURE_CONFIG marker-validated loopback fixture"]
fn postgres_exact_copied_batch_uses_primitive_key_and_refuses_old_bigint_string_projection() {
    let path = std::env::var_os("DATAZEN_PG_FIXTURE_CONFIG").expect("explicit disposable fixture");
    let fixture: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(fixture["host"], "127.0.0.1");
    assert_eq!(fixture["database"], "datazen_e2e");
    let port = u16::try_from(fixture["port"].as_u64().unwrap()).unwrap();
    assert_ne!(port, 0);
    let user = fixture["user"].as_str().unwrap();
    let password = fixture["password"].as_str().unwrap();
    let client = std::path::Path::new(fixture["client"].as_str().unwrap());
    assert!(client.is_absolute() && client.is_file());
    let sql = |statement: &str| {
        let result = std::process::Command::new(client)
            .args([
                "-X",
                "-qAt",
                "-w",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "127.0.0.1",
                "-p",
            ])
            .arg(port.to_string())
            .args(["-U", user, "-d", "datazen_e2e", "-c"])
            .arg(format!("SET statement_timeout='8s'; {statement}"))
            .env("PGPASSWORD", password)
            .env("PGCONNECT_TIMEOUT", "8")
            .output()
            .expect("isolated psql starts");
        assert!(
            result.status.success(),
            "isolated psql operation failed (no connection diagnostics emitted)"
        );
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        sql("SELECT marker FROM public.rune_e2e_fixture;"),
        "datazen-rune-disposable"
    );
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let small = format!("strict_small_{suffix}");
    let large = format!("strict_large_{suffix}");
    sql(&format!(
        "CREATE TABLE public.{small}(id BIGINT NOT NULL,tenant TEXT NOT NULL,note TEXT,PRIMARY KEY(id,tenant));
         INSERT INTO public.{small} VALUES(7,'a','old'),(7,'b',NULL),(7,'c','control');
         CREATE TABLE public.{large}(id BIGINT NOT NULL,tenant TEXT NOT NULL,note TEXT,PRIMARY KEY(id,tenant));
         INSERT INTO public.{large} VALUES(9223372036854775807,'a','old'),(9223372036854775807,'b',NULL),(9223372036854775807,'c','control');"
    ));
    let snapshot = |table: &str| {
        sql(&format!(
        "SELECT id::text,tenant,COALESCE(note,'<NULL>'),pg_typeof(id)::text FROM public.{table} ORDER BY tenant;"
    ))
    };
    let old_small = snapshot(&small);
    let old_large = snapshot(&large);
    let root = tempfile::tempdir().unwrap();
    let mut config = sqlite_config("strict-page", Some("datazen_e2e".into()));
    config.database_type = "postgresql".into();
    config.host = Some("127.0.0.1".into());
    config.port = Some(port);
    config.username = Some(user.to_owned());
    config.password = Some(password.to_owned());
    config.schema = Some("public".into());
    let mut adapter = opened(root.path(), config);

    let read_large = read(&mut adapter, &large, 2);
    assert!(
        !read_large.primitive_identity_proven,
        "legacy PG safe_integer string is not a driver-typed integer proof"
    );
    let large_batch = copied_batch(&read_large);
    assert!(commit(&mut adapter, 2, large_batch).is_err());
    assert_eq!(snapshot(&large), old_large);

    let read_small = read(&mut adapter, &small, 3);
    assert!(read_small.primitive_identity_proven);
    let batch = copied_batch(&read_small);
    let mut wrong = batch.clone();
    wrong.rows[1].changes[0].1 = Some("not actual NULL".into());
    assert!(commit(&mut adapter, 3, wrong).is_err());
    assert_eq!(snapshot(&small), old_small);
    let review = preview(&mut adapter, 3, 20, batch.clone()).unwrap();
    assert_eq!(review.updates.len(), 2);
    assert_eq!(snapshot(&small), old_small);
    // The actual Core plan must bind its proven primitive identity, not the
    // displayed string. This goes through the ordinary native commit worker.
    assert_eq!(commit(&mut adapter, 3, batch).unwrap(), 2);
    assert_eq!(
        snapshot(&small),
        "7|a|copied|bigint\n7|b|copied|bigint\n7|c|control|bigint"
    );
    assert_eq!(snapshot(&large), old_large);
    drop(adapter);
    sql(&format!("DROP TABLE public.{small}, public.{large};"));
}
