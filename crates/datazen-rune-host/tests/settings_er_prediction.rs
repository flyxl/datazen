//! A real read-only SQLite attachment and the same Settings and ER views as the native app.
use datazen::connection::{ConnectionRepository, ConnectionScope};
use datazen_driver_api::{ConnectionConfig, DatabaseDriver};
use datazen_driver_sqlite::SqliteDriver;
use datazen_rune_host::{FileConnectionRepository, LiveAdapter};
use datazen_ui::{app_poll, start_shared_app_state, view, AppState};
use rune::{Env, Runtime};
use serde_json::json;
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn seed(root: &Path) {
    let db = root.join("schema.sqlite");
    fs::File::create(&db).unwrap();
    let config = |read_only| -> ConnectionConfig {
        serde_json::from_value(
            json!({"id":"fixture","name":"Fixture","databaseType":"sqlite",
            "database":db,"readOnly":read_only}),
        )
        .unwrap()
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let driver = SqliteDriver::new();
            let handle = driver.connect(&config(false)).await.unwrap();
            for sql in [
                "CREATE TABLE users(id INTEGER PRIMARY KEY)",
                "CREATE TABLE orders(id INTEGER PRIMARY KEY, user_id INTEGER)",
                "CREATE TABLE notes(id INTEGER PRIMARY KEY, owner INTEGER REFERENCES users(id))",
            ] {
                driver.execute(&handle, sql).await.unwrap();
            }
            driver.disconnect(handle).await.unwrap();
            FileConnectionRepository::open(&root.join("connections.json"))
                .unwrap()
                .save(&ConnectionScope::new("desktop"), config(true))
                .await
                .unwrap();
        });
}

fn launch(root: &Path) -> Runtime<AppState> {
    let repository = FileConnectionRepository::open(&root.join("connections.json")).unwrap();
    let adapter = LiveAdapter::with_data_dir(Arc::new(repository), root);
    let state = start_shared_app_state(Some(Box::new(adapter)));
    let mut rt = Runtime::new(
        state,
        view,
        (1440., 900.),
        Env {
            scale: 1.,
            system_dark: false,
        },
    );
    rt.poll = Some(app_poll);
    rt.frame(0.);
    rt.update(|s, _| s.open_connection("fixture"));
    wait(&mut rt, |rt| {
        rt.state.desktop_connection.as_deref() == Some("fixture")
            && rt.state.connect_loading.is_none()
    });
    rt
}

fn wait(rt: &mut Runtime<AppState>, condition: impl Fn(&Runtime<AppState>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !condition(rt) {
        assert!(
            Instant::now() < deadline,
            "fixture did not reach the expected mounted state"
        );
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(10));
    }
    rt.settle_all();
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    rt.settle_all();
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
    rt.settle_all();
}

fn er(rt: &mut Runtime<AppState>) {
    rt.update(|s, _| s.open_er());
    wait(rt, |rt| rt.find("er-diagram-toggle-prediction").is_some());
}

fn lines(rt: &Runtime<AppState>, inferred: bool) {
    let elements = rt.elements();
    let keys = elements
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.as_deref())
        .collect::<Vec<_>>();
    assert!(
        keys.contains(&"er-edge-notes-0"),
        "declared FK must always draw"
    );
    assert_eq!(keys.contains(&"er-edge-prediction-0~"), inferred);
}

#[test]
fn settings_and_er_share_the_saved_prediction_on_real_sqlite() {
    let profile = tempfile::tempdir().unwrap();
    seed(profile.path());
    let settings = profile.path().join("settings.json");
    fs::write(&settings, br#"{"ui":{"language":"en"},"keep":47}"#).unwrap();
    let db = profile.path().join("schema.sqlite");
    let original_db = fs::read(&db).unwrap();
    let mut rt = launch(profile.path());
    er(&mut rt);
    lines(&rt, false);
    press(&mut rt, "rail-settings");
    press(&mut rt, "settings-nav-editor");
    let elements = rt.elements();
    let y = |key: &str| {
        elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing Editor row {key}"))
            .rect[1]
    };
    assert!(
        y("settings-completion-quote-policy-row") < y("settings-toggle-enableFkPrediction"),
        "React places FK prediction after completion and before keyboard bindings"
    );
    press(&mut rt, "settings-toggle-enableFkPrediction-switch");
    assert!(rt.state.desktop.native_fk_prediction().unwrap().enabled);
    press(&mut rt, "settings-back");
    er(&mut rt);
    lines(&rt, true);
    drop(rt);
    let mut rt = launch(profile.path());
    er(&mut rt);
    lines(&rt, true);
    press(&mut rt, "er-diagram-toggle-prediction");
    lines(&rt, false);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    assert_eq!(json["enableFkPrediction"], false);
    assert_eq!(json["keep"], 47);
    assert_eq!(fs::read(db).unwrap(), original_db);
}
