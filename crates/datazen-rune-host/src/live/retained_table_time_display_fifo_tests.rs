//! Real Native host FIFO; no window, external DB, settings or user profile.
use super::{ConnectionService, LiveAdapter};
use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
use crate::store::test_support::sqlite_config;
use crate::FileConnectionRepository;
use datazen_ui_api::{
    native_batch_export::{DataFormat, Outcome},
    native_grid_export::{Page, Request, Scope},
    native_table_time_display as dto,
    ports::{ExportPort, PreferencesPort, TablePort},
    AdapterDelivery, AdapterJob, DesktopAdapter, NativeTablePage,
};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RAW: &str = "2025-02-03T04:05:06+02:00";
const TABLE: &str = "events";
const CONNECTION: &str = "temporal-fixture";
const SESSION: u32 = 1;

fn poll<T>(host: &mut LiveAdapter, match_one: impl Fn(AdapterDelivery) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(answer) = host.poll_jobs().into_iter().find_map(&match_one) {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the Native FIFO"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn candidate(host: &LiveAdapter, prior: u32, reserved: u32) -> dto::Candidate {
    dto::Candidate {
        owner: dto::Owner {
            context: host
                .native_table_time_display_context()
                .expect("qualified attachment and epoch"),
            ui_tab: 7,
            read_generation: reserved,
            catalog_database: "main".into(),
            catalog_schema: "main".into(),
            physical_database: "main".into(),
            physical_namespace: None,
            table: TABLE.into(),
            page: 0,
            page_size: 25,
        },
        prior_read_generation: prior,
        primary_key: "id".into(),
    }
}

fn read_retained(
    host: &mut LiveAdapter,
    request: dto::Candidate,
) -> (NativeTablePage, dto::Delivery) {
    let expected = request.owner.clone();
    assert!(host.begin_native_table_time_display(request));
    let (page, proof) = poll(host, |answer| match answer {
        AdapterDelivery::NativeTableTimeDisplay {
            generation,
            page,
            proof,
        } if generation == expected.read_generation => Some((page, proof)),
        _ => None,
    });
    let proof = proof.expect("same-snapshot cell evidence");
    assert_eq!(proof.owner, expected);
    (page.expect("retained page"), proof)
}

fn assert_commit(host: &mut LiveAdapter, expected: &dto::Ack) {
    assert!(
        poll(host, |answer| match answer {
            AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed }
                if &ack == expected =>
                Some(committed),
            _ => None,
        }),
        "matching FIFO promotion confirmed"
    );
}

fn export_loaded(host: &mut LiveAdapter, generation: u32, path: &Path) -> Outcome {
    host.begin_native_grid_export(Request {
        page: Page {
            connection: CONNECTION.into(),
            session: SESSION,
            generation,
            table: TABLE.into(),
            bound: None,
        },
        scope: Scope::Loaded(vec![0]),
        columns: vec!["id".into(), "stamp".into()],
        format: DataFormat::Csv,
        path: path.to_owned(),
    })
    .expect("grid export queued on same FIFO")
    .result
    .recv_timeout(Duration::from_secs(5))
    .expect("export answered")
}

#[test]
fn native_time_display_fifo_embargoes_raw_export_until_exact_ack() {
    let xdg = tempfile::tempdir().unwrap();
    let root = xdg.path().join("datazen-native");
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let database = root.join("fixture.sqlite");
    {
        let setup = rusqlite::Connection::open(&database).unwrap();
        setup
            .execute_batch(
                "CREATE TABLE events (id INTEGER PRIMARY KEY, stamp DATETIME, plain TEXT)",
            )
            .unwrap();
        setup
            .execute(
                "INSERT INTO events VALUES (1, ?1, ?1), (2, NULL, NULL)",
                [RAW],
            )
            .unwrap();
    }
    let profile = root.join("connections.json");
    let repository = Arc::new(FileConnectionRepository::open(&profile).unwrap());
    let mut config = sqlite_config(CONNECTION, Some(database.to_str().unwrap().into()));
    config.read_only = true;
    futures_executor::block_on(
        ConnectionService::new(repository.clone()).save(&crate::host_connection_scope(), config),
    )
    .unwrap();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o600)).unwrap();
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &profile,
        override_present: false,
        xdg_data_home: Some(xdg.path().as_os_str()),
        home: None,
    })
    .expect("synthetic persisted default profile");
    let profile_before = fs::read(&profile).unwrap();
    let db_before = fs::read(&database).unwrap();
    let mut host = LiveAdapter::with_file_repository(repository, &root);
    assert!(
        host.read_native_time_display_settings().is_none(),
        "no unapproved authority"
    );
    host = host.with_startup_diagnostics(anchor);
    assert_eq!(
        host.read_native_time_display_settings(),
        Some(dto::SettingsView::Writable { enabled: false })
    );

    assert!(host.begin_job(AdapterJob::OpenConnection {
        generation: SESSION,
        id: CONNECTION.into()
    }));
    poll(&mut host, |answer| match answer {
        AdapterDelivery::ConnectionOpened {
            generation: SESSION,
            catalog,
            ..
        } => Some(catalog),
        _ => None,
    })
    .expect("actual readonly connection");

    let stock_generation = 2;
    assert!(host.begin_job(AdapterJob::ReadTable {
        generation: stock_generation,
        table: TABLE.into(),
        page: 0,
        page_size: 25,
        sort: None,
        filter: None,
        structured: vec![],
    }));
    let stock = poll(&mut host, |answer| match answer {
        AdapterDelivery::NativeTablePage {
            generation: 2,
            page,
        } => Some(page),
        _ => None,
    })
    .expect("stock page");
    assert_eq!(stock.page.rows[0][1], RAW);
    assert!(
        host.native_table_time_display_context().is_none(),
        "default-off raw-only read"
    );

    let permit = host
        .begin_native_time_display_settings_review()
        .expect("exact review");
    assert_eq!(
        host.write_native_time_display_settings(permit.revision, true),
        Ok(dto::SettingsSave::Saved { enabled: true })
    );
    let request = candidate(&host, stock_generation, 3);
    let (page, proof) = read_retained(&mut host, request);
    assert_eq!(
        page.page.rows, stock.page.rows,
        "original raw display bytes"
    );
    assert_eq!(
        proof.cells,
        vec![dto::CellEvidence {
            row: 0,
            ordinal: 1,
            raw_name: "stamp".into(),
            declaration: dto::TemporalDeclaration::DateTime,
            raw_text: RAW.into(),
        }]
    );

    let before_ack = root.join("before.csv");
    assert!(matches!(
        export_loaded(&mut host, 3, &before_ack),
        Outcome::Failed(_)
    ));
    assert!(!before_ack.exists());
    assert!(matches!(
        export_loaded(&mut host, 2, &root.join("stock.csv")),
        Outcome::Saved
    ));
    let mut forged = dto::Ack {
        owner: proof.owner.clone(),
        ticket: proof.ticket,
    };
    forged.owner.ui_tab += 1;
    assert!(
        !host.accept_native_table_time_display(forged),
        "wrong owner cannot consume offer"
    );
    let exact = dto::Ack {
        owner: proof.owner,
        ticket: proof.ticket,
    };
    assert!(host.accept_native_table_time_display(exact.clone()));
    assert!(
        !host.accept_native_table_time_display(exact.clone()),
        "replay cannot queue a second ACK"
    );
    assert_commit(&mut host, &exact);
    let accepted = root.join("accepted.csv");
    assert!(matches!(
        export_loaded(&mut host, 3, &accepted),
        Outcome::Saved
    ));
    assert!(
        fs::read_to_string(accepted).unwrap().contains(RAW),
        "export uses typed raw rows"
    );

    // A successfully committed offer could arrive after its route left.
    // In that case UI still owns raw 3, so its exact export must still work.
    let request = candidate(&host, 3, 4);
    let (_, abandoned) = read_retained(&mut host, request.clone());
    let ack = dto::Ack {
        owner: abandoned.owner,
        ticket: abandoned.ticket,
    };
    assert!(host.accept_native_table_time_display(ack.clone()));
    assert_commit(&mut host, &ack);
    host.retire_native_table_time_display(&request);
    assert!(matches!(
        export_loaded(&mut host, 3, &root.join("previous.csv")),
        Outcome::Saved
    ));
    assert!(matches!(
        export_loaded(&mut host, 2, &root.join("stock-still.csv")),
        Outcome::Saved
    ));

    // Skipped wire generations never invalidate an exact accepted seed.
    assert!(!host.begin_native_table_time_display(request));
    let request = candidate(&host, 3, 6);
    let (_, pending) = read_retained(&mut host, request.clone());
    let permit = host
        .begin_native_time_display_settings_review()
        .expect("disable review");
    assert_eq!(
        host.write_native_time_display_settings(permit.revision, false),
        Ok(dto::SettingsSave::Saved { enabled: false })
    );
    assert!(!host.accept_native_table_time_display(dto::Ack {
        owner: pending.owner,
        ticket: pending.ticket
    }));
    host.retire_native_table_time_display(&request);
    assert!(matches!(
        export_loaded(&mut host, 6, &root.join("stale.csv")),
        Outcome::Failed(_)
    ));
    assert_eq!(
        fs::read(database).unwrap(),
        db_before,
        "retained path never writes SQLite"
    );
    assert_eq!(
        fs::read(profile).unwrap(),
        profile_before,
        "no profile changes"
    );
}
