//! Headless Native table transaction journey against the isolated PostgreSQL fixture.

use std::{
    fs,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use datazen::connection::{ConnectionRepository, ConnectionScope};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

fn wait(rt: &mut Runtime<AppState>, label: &str, predicate: impl Fn(&Runtime<AppState>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !predicate(rt) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {label}; cell={:?}, rows={}, cols={}, dirty={}, table_loading={:?}, commit_loading={:?}, read_error={:?}, status_error={}, pending_commit={}, controls={}, tx_error={}, begin={}, commit={}, rollback={}",
            rt.state.grid.cell(0, 1),
            rt.state.grid.rows,
            rt.state.grid.cols,
            rt.state.grid.dirty_cells(),
            rt.state.table_loading,
            rt.state.commit_loading,
            rt.elements().into_iter().find(|element| element.key.as_deref() == Some("table-read-error")).and_then(|element| element.text),
            rt.find("table-status-error").is_some(),
            rt.find("pending-commit").is_some(),
            rt.find("table-tx-controls").is_some(),
            rt.find("table-transaction-error").is_some(),
            rt.find("table-tx-begin").is_some(),
            rt.find("table-tx-commit").is_some(),
            rt.find("table-tx-rollback").is_some(),
        );
        rt.frame(1.0 / 60.0);
        thread::sleep(Duration::from_millis(10));
    }
    rt.settle_all();
}

fn stable(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| {
        !element.exiting
            && element.key.as_deref() == Some(key)
            && !element.moving
            && element.opacity >= 0.99
            && element.layer_opacity >= 0.99
    })
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    // Settling takes effect on the next frame. The error banner can move the
    // rollback button between pointer-down and pointer-up otherwise.
    rt.frame(0.0);
    assert!(stable(rt, key), "unstable interactive node {key}");
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing interactive node {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn enter_value(rt: &mut Runtime<AppState>, value: &str) {
    press(rt, "cell-0-1");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Text(value.to_owned()),
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

fn postgres_config(id: &str, port: u16) -> ConnectionConfig {
    serde_json::from_value(json!({
        "id": id,
        "name": "Native table transaction fixture",
        "databaseType": "postgresql",
        "database": "datazen_restore_window",
        "schema": "public",
        "host": "127.0.0.1",
        "port": port,
        "username": "datazen_e2e",
        "sslMode": "disable"
    }))
    .expect("isolated PostgreSQL profile config")
}

fn fixture_driver(config: &ConnectionConfig) -> std::sync::Arc<dyn DatabaseDriver> {
    datazen_driver_bundle::factories()
        .find(|factory| factory.driver_id() == config.database_type)
        .expect("fixture driver must be linked")
        .create()
}

fn postgres_value(config: &ConnectionConfig, table: &str) -> String {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let driver = fixture_driver(config);
        let handle = driver.connect(config).await.unwrap();
        let result = driver
            .query(
                &handle,
                &format!("SELECT label FROM public.{table} WHERE id = 1"),
            )
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
        match result.rows[0][0].as_ref().unwrap() {
            datazen_driver_api::Value::String(value) => value.clone(),
            value => panic!("expected a text value, received {value:?}"),
        }
    })
}

fn create_table(config: &ConnectionConfig, table: &str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let driver = fixture_driver(config);
        let handle = driver.connect(config).await.unwrap();
        driver
            .execute(
                &handle,
                &format!(
                    "CREATE TABLE public.{table} (id integer PRIMARY KEY, label text NOT NULL CHECK (label <> 'reject'))"
                ),
            )
            .await
            .unwrap();
        driver
            .execute(
                &handle,
                &format!("INSERT INTO public.{table} VALUES (1, 'before')"),
            )
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
    });
}

fn drop_table(config: &ConnectionConfig, table: &str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let driver = fixture_driver(config);
        let handle = driver.connect(config).await.unwrap();
        driver
            .execute(&handle, "SET lock_timeout = '2s'")
            .await
            .unwrap();
        driver
            .execute(&handle, &format!("DROP TABLE IF EXISTS public.{table}"))
            .await
            .unwrap();
        driver.disconnect(handle).await.unwrap();
    });
}

fn launch(data: &Path, config: ConnectionConfig) -> Runtime<AppState> {
    let repository =
        Arc::new(FileConnectionRepository::open(&data.join("connections.json")).unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        repository
            .save(&ConnectionScope::new("desktop"), config)
            .await
            .unwrap();
    });
    let adapter = LiveAdapter::with_data_dir(repository, data);
    let mut rt = Runtime::new(
        start_shared_app_state(Some(Box::new(adapter))),
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.poll = Some(app_poll);
    rt.on_key = Some(datazen_ui::app_key);
    rt.frame(0.0);
    rt
}

#[test]
#[ignore = "requires the isolated PostgreSQL restore fixture on 127.0.0.1"]
fn table_edits_share_the_manual_runtime_transaction_and_keep_failures_staged() {
    let port = std::env::var("DATAZEN_RESTORE_WINDOW_TEST_PG_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let profile = tempfile::tempdir().unwrap();
    let id = format!("native_table_tx_{suffix}");
    let table = format!("native_tx_{suffix}");
    let config = postgres_config(&id, port);
    fs::write(
        profile.path().join("settings.json"),
        br#"{"safeMode":false}"#,
    )
    .unwrap();
    create_table(&config, &table);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut rt = launch(profile.path(), config.clone());
        rt.update(|state, _| state.open_connection(&id));
        wait(&mut rt, "the isolated PostgreSQL catalog", |rt| {
            rt.state.desktop_connection.as_deref() == Some(id.as_str())
                && rt.state.connect_loading.is_none()
                && rt.state.desktop_catalog.is_some()
        });
        rt.update(|state, _| {
            state
                .open_table_tab(&table)
                .expect("open the fixture table tab");
        });
        wait(&mut rt, "the Native table page", |rt| {
            rt.state.grid.has_page()
                && rt.state.grid.table_label() == table
                && rt.state.table_loading.is_none()
                && rt.elements().into_iter().any(|element| {
                    !element.exiting
                        && element.key.as_deref() == Some("table-tx-begin")
                        && !element.moving
                        && element.opacity >= 0.99
                })
        });
        assert_eq!(
            rt.state.grid.cell(0, 1),
            "before",
            "the isolated row loaded"
        );

        // Rollback: the grid commit is executed inside the exact manual
        // Runtime session used by table reads, while another connection still
        // observes the original value.
        press(&mut rt, "table-tx-begin");
        wait(&mut rt, "manual transaction begin", |rt| {
            stable(rt, "table-tx-rollback")
        });
        rt.update(|state, _| state.reload_table_page());
        wait(&mut rt, "table page in the manual Runtime session", |rt| {
            rt.state.grid.rows == 1
                && rt.state.grid.cell(0, 1) == "before"
                && rt.state.table_loading.is_none()
        });
        enter_value(&mut rt, "rolled_back");
        assert_eq!(rt.state.grid.cell(0, 1), "rolled_back");
        assert!(rt.state.grid.dirty_cells() > 0);
        wait(&mut rt, "staged edit toolbar", |rt| {
            stable(rt, "pending-commit")
        });
        press(&mut rt, "pending-commit");
        wait(&mut rt, "staged edit inside transaction", |rt| {
            rt.state.grid.cell(0, 1) == "rolled_back"
                && rt.state.commit_loading.is_none()
                && rt.state.table_loading.is_none()
                && stable(rt, "table-tx-rollback")
        });
        assert_eq!(postgres_value(&config, &table), "before");
        press(&mut rt, "table-tx-rollback");
        wait(&mut rt, "manual transaction rollback", |rt| {
            rt.state.grid.cell(0, 1) == "before"
                && rt.state.table_loading.is_none()
                && stable(rt, "table-tx-begin")
        });
        assert_eq!(postgres_value(&config, &table), "before");

        // Commit: the same edit path becomes visible to an independent session
        // only after the transaction toolbar commits.
        press(&mut rt, "table-tx-begin");
        wait(&mut rt, "second manual transaction", |rt| {
            stable(rt, "table-tx-rollback")
        });
        enter_value(&mut rt, "committed");
        assert_eq!(rt.state.grid.cell(0, 1), "committed");
        wait(&mut rt, "second staged edit toolbar", |rt| {
            stable(rt, "pending-commit")
        });
        press(&mut rt, "pending-commit");
        wait(&mut rt, "second staged edit", |rt| {
            rt.state.grid.cell(0, 1) == "committed"
                && rt.state.commit_loading.is_none()
                && rt.state.table_loading.is_none()
                && stable(rt, "table-tx-commit")
        });
        assert_eq!(postgres_value(&config, &table), "before");
        press(&mut rt, "table-tx-commit");
        wait(&mut rt, "manual transaction commit", |rt| {
            stable(rt, "table-tx-begin")
        });
        assert_eq!(postgres_value(&config, &table), "committed");

        // A PostgreSQL constraint violation aborts the manual transaction. The
        // error banner remains visible with the staged value; rollback clears
        // the edit and restores the committed row.
        press(&mut rt, "table-tx-begin");
        wait(&mut rt, "failure transaction begin", |rt| {
            stable(rt, "table-tx-rollback")
        });
        enter_value(&mut rt, "reject");
        press(&mut rt, "pending-commit");
        wait(&mut rt, "constraint failure", |rt| {
            rt.find("table-status-error").is_some()
                && stable(rt, "pending-commit")
                && stable(rt, "table-tx-rollback")
                && rt.state.commit_loading.is_none()
                && rt.state.table_loading.is_none()
        });
        assert_eq!(rt.state.grid.cell(0, 1), "reject");
        assert_eq!(postgres_value(&config, &table), "committed");
        press(&mut rt, "table-tx-rollback");
        wait(&mut rt, "failed transaction rollback", |rt| {
            rt.state.grid.cell(0, 1) == "committed"
                && rt.state.table_loading.is_none()
                && stable(rt, "table-tx-begin")
        });
        assert_eq!(postgres_value(&config, &table), "committed");
    }));

    if result.is_ok() {
        drop_table(&config, &table);
    }
    result.unwrap();
}
