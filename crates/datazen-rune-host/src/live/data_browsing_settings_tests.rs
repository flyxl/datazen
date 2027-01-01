use super::*;
use crate::store::FileConnectionRepository;
use datazen_ui_api::ports::PreferencesPort;
use datazen_ui_api::{NativeTimestampRendererUpdate, NativeValuePresentationUpdate};

fn adapter(data_dir: &Path) -> LiveAdapter {
    let repository = Arc::new(
        FileConnectionRepository::open(&data_dir.join("connections.json"))
            .unwrap_or_else(|error| panic!("open isolated connection repository: {error}")),
    );
    LiveAdapter::with_data_dir(repository, data_dir)
}

fn write_settings(data_dir: &Path, document: &serde_json::Value) -> PathBuf {
    let path = data_dir.join("settings.json");
    let bytes = serde_json::to_vec_pretty(document)
        .unwrap_or_else(|error| panic!("encode isolated settings: {error}"));
    std::fs::write(&path, bytes).unwrap_or_else(|error| panic!("write isolated settings: {error}"));
    path
}

#[test]
fn estimate_threshold_writes_only_its_setting_and_survives_reopen() {
    let dir =
        tempfile::tempdir().unwrap_or_else(|error| panic!("create isolated data dir: {error}"));
    let path = write_settings(
        dir.path(),
        &serde_json::json!({
            "rowCountEstimateThreshold": 75,
            "rowCountMode": "estimated",
            "future": { "keep": true }
        }),
    );
    let mut host = adapter(dir.path());
    assert_eq!(host.read_native_row_count_estimate_threshold(), Ok(75));
    host.write_native_row_count_estimate_threshold(42)
        .unwrap_or_else(|error| panic!("save isolated row threshold: {error}"));

    let stored: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("read saved settings: {error}")),
    )
    .unwrap_or_else(|error| panic!("parse saved settings: {error}"));
    assert_eq!(stored["rowCountEstimateThreshold"], 42);
    assert_eq!(stored["rowCountMode"], "estimated");
    assert_eq!(stored["future"]["keep"], true);

    drop(host);
    let reopened = adapter(dir.path());
    assert_eq!(reopened.read_native_row_count_estimate_threshold(), Ok(42));
}

#[test]
fn value_presentation_save_merges_only_dirty_paths_and_preserves_unknown_fields() {
    let dir =
        tempfile::tempdir().unwrap_or_else(|error| panic!("create isolated data dir: {error}"));
    let path = write_settings(
        dir.path(),
        &serde_json::json!({
            "valuePresentation": {
                "version": 1,
                "renderers": {
                    "other.renderer": { "enabled": true, "options": { "keep": 17 } },
                    "datazen.timestamp": {
                        "enabled": false,
                        "options": { "format": "iso", "displayTimeZone": { "kind": "utc" } }
                    }
                },
                "rules": [{ "name": "existing" }],
                "columnOverrides": { "c1|db|schema|table|column": { "mode": "raw" } },
                "futureField": { "preserve": [1, 2, 3] }
            },
            "rowCountEstimateThreshold": 99,
            "unrelated": "preserve"
        }),
    );
    let mut host = adapter(dir.path());
    let saved = host
        .update_native_value_presentation_settings(NativeValuePresentationUpdate {
            timestamp_renderer: Some(NativeTimestampRendererUpdate {
                enabled: true,
                options: serde_json::json!({
                    "interpretation": { "kind": "native" },
                    "format": "iso-tz",
                    "displayTimeZone": { "kind": "iana", "name": "Asia/Shanghai" }
                }),
            }),
            rules: Some(vec![serde_json::json!({ "name": "updated" })]),
            column_override: None,
        })
        .unwrap_or_else(|error| panic!("save isolated presentation settings: {error}"));
    assert_eq!(saved["renderers"]["datazen.timestamp"]["enabled"], true);
    assert_eq!(saved["rules"][0]["name"], "updated");
    assert_eq!(saved["renderers"]["other.renderer"]["options"]["keep"], 17);
    assert_eq!(
        saved["columnOverrides"]["c1|db|schema|table|column"]["mode"],
        "raw"
    );
    assert_eq!(saved["futureField"]["preserve"][2], 3);

    let document: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("read saved settings: {error}")),
    )
    .unwrap_or_else(|error| panic!("parse saved settings: {error}"));
    assert_eq!(document["rowCountEstimateThreshold"], 99);
    assert_eq!(document["unrelated"], "preserve");
    drop(host);

    let reopened = adapter(dir.path());
    let read_back = reopened
        .read_native_value_presentation_settings()
        .unwrap_or_else(|error| panic!("read back presentation settings: {error}"));
    assert_eq!(read_back, saved);
}

#[test]
fn stale_windows_edit_different_value_presentation_paths_on_the_real_fresh_file() {
    use datazen_ui_api::NativeColumnPresentationOverrideUpdate;
    let dir = tempfile::tempdir().unwrap();
    let path = write_settings(
        dir.path(),
        &serde_json::json!({
            "valuePresentation": {
                "version": 1,
                "renderers": {"other.renderer": {"enabled": true, "options": {"keep": 17}}},
                "rules": [{"name": "old"}],
                "columnOverrides": {"peer": {"mode": "raw"}},
                "futureField": {"preserve": true}
            },
            "other": {"keep": 31}
        }),
    );
    let mut first = adapter(dir.path());
    let mut second = adapter(dir.path());
    let observed = first.read_native_value_presentation_settings().unwrap();
    assert_eq!(
        second.read_native_value_presentation_settings().unwrap(),
        observed
    );
    // Both windows observed the old snapshot. A saves the renderer first.
    let options = serde_json::json!({
        "interpretation": {"kind": "native"},
        "format": "iso-tz",
        "displayTimeZone": {"kind": "utc"}
    });
    first
        .update_native_value_presentation_settings(NativeValuePresentationUpdate {
            timestamp_renderer: Some(NativeTimestampRendererUpdate {
                enabled: true,
                options: options.clone(),
            }),
            rules: None,
            column_override: None,
        })
        .unwrap();
    // The second adapter still holds its own earlier snapshot, and sends only
    // its explicit rules+column command. The real file repository must merge
    // with the latest file instead of that stale cache.
    assert_eq!(
        second.read_native_value_presentation_settings().unwrap(),
        observed
    );
    let rules = vec![serde_json::json!({"name":"new"})];
    let key = serde_json::to_string(&serde_json::json!([
        "connection-1",
        "",
        null,
        "Orders",
        "CreatedAt"
    ]))
    .unwrap();
    let receipt = second
        .update_native_value_presentation_settings(NativeValuePresentationUpdate {
            timestamp_renderer: None,
            rules: Some(rules.clone()),
            column_override: Some(NativeColumnPresentationOverrideUpdate {
                connection_id: "connection-1".into(),
                database: Some("".into()),
                namespace: None,
                table: "Orders".into(),
                column: "CreatedAt".into(),
                override_value: Some(serde_json::json!({"mode": "raw"})),
            }),
        })
        .unwrap();
    assert_eq!(
        receipt["renderers"]["datazen.timestamp"],
        serde_json::json!({"enabled": true, "options": options})
    );
    assert_eq!(
        receipt["renderers"]["other.renderer"]["options"]["keep"],
        17
    );
    assert_eq!(receipt["rules"], serde_json::json!(rules));
    assert_eq!(receipt["columnOverrides"][key]["mode"], "raw");
    assert_eq!(receipt["columnOverrides"]["peer"]["mode"], "raw");
    assert_eq!(receipt["futureField"]["preserve"], true);
    let on_disk: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(on_disk["other"]["keep"], 31);
    assert_eq!(on_disk["valuePresentation"], receipt);
    drop(first);
    drop(second);
    assert_eq!(
        adapter(dir.path())
            .read_native_value_presentation_settings()
            .unwrap(),
        receipt
    );
}

#[test]
fn rules_refuse_unknown_versions_and_malformed_settings_without_writing() {
    let dir =
        tempfile::tempdir().unwrap_or_else(|error| panic!("create isolated data dir: {error}"));
    let future = serde_json::json!({
        "version": 2,
        "renderers": {},
        "futureField": "keep"
    });
    let path = write_settings(
        dir.path(),
        &serde_json::json!({ "valuePresentation": future }),
    );
    let original =
        std::fs::read(&path).unwrap_or_else(|error| panic!("read initial settings: {error}"));
    let mut host = adapter(dir.path());
    assert!(host
        .update_native_value_presentation_settings(NativeValuePresentationUpdate {
            timestamp_renderer: None,
            rules: Some(vec![serde_json::json!({ "name": "must not land" })]),
            column_override: None,
        })
        .is_err());
    assert_eq!(
        std::fs::read(&path).unwrap_or_else(|error| panic!("read settings after refusal: {error}")),
        original
    );

    write_settings(
        dir.path(),
        &serde_json::json!({ "valuePresentation": null, "keep": true }),
    );
    let malformed =
        std::fs::read(&path).unwrap_or_else(|error| panic!("read malformed settings: {error}"));
    assert!(host
        .update_native_value_presentation_settings(NativeValuePresentationUpdate {
            timestamp_renderer: Some(NativeTimestampRendererUpdate {
                enabled: true,
                options: serde_json::json!({}),
            }),
            rules: None,
            column_override: None,
        })
        .is_err());
    assert_eq!(
        std::fs::read(&path)
            .unwrap_or_else(|error| panic!("read settings after malformed refusal: {error}")),
        malformed
    );
}

#[test]
fn scalar_preferences_keep_their_keys_defaults_and_last_committed_values() {
    let dir = tempfile::tempdir().unwrap();
    let mut document = serde_json::json!({"peer": ["unchanged"]});
    let path = write_settings(dir.path(), &document);
    macro_rules! check {
        ($read:ident, $write:ident, $key:literal, $default:expr) => {{
            document[$key] = serde_json::json!("not a boolean");
            write_settings(dir.path(), &document);
            let mut live = adapter(dir.path());
            assert_eq!(live.$read(), Ok($default));
            let next = !$default;
            live.$write(next).unwrap();
            document[$key] = serde_json::json!(next);
            assert_eq!(live.$read(), Ok(next));
            let actual: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(actual, document);
            let mut reopened = adapter(dir.path());
            assert_eq!(reopened.$read(), Ok(next));
            std::fs::write(&path, b"[").unwrap();
            assert!(reopened.$write($default).is_err());
            assert_eq!(reopened.$read(), Ok(next));
            assert_eq!(std::fs::read(&path).unwrap(), b"[");
        }};
    }
    check!(
        read_native_confirm_row_delete,
        write_native_confirm_row_delete,
        "confirmOnDelete",
        true
    );
    check!(
        read_native_auto_commit,
        write_native_auto_commit,
        "autoCommit",
        true
    );
    check!(
        read_native_confirm_dangerous_execution,
        write_native_confirm_dangerous_execution,
        "confirmDangerousExecution",
        true
    );
    check!(
        read_native_ai_strict_egress,
        write_native_ai_strict_egress,
        "aiStrictEgress",
        true
    );
    check!(
        read_native_auto_chart_on_query,
        write_native_auto_chart_on_query,
        "autoChartOnQuery",
        false
    );
    check!(
        read_native_grid_alternating_rows,
        write_native_grid_alternating_rows,
        "gridAlternatingRows",
        true
    );
    check!(
        read_native_grid_row_numbers,
        write_native_grid_row_numbers,
        "gridRowNumbers",
        true
    );
    check!(
        read_native_grid_auto_hide_scrollbar,
        write_native_grid_auto_hide_scrollbar,
        "gridAutoHideScrollbar",
        false
    );
}

#[test]
fn table_data_projection_matches_every_scalar_read_and_does_not_write() {
    use datazen_ui_api::types::{
        DefaultTableSort, GridDensity, RowCountMode, TableDataPreferences,
    };

    fn scalars(host: &LiveAdapter) -> TableDataPreferences {
        TableDataPreferences {
            row_count_mode: host.read_native_row_count_mode().unwrap(),
            row_count_estimate_threshold: host.read_native_row_count_estimate_threshold().unwrap(),
            default_table_sort: host.read_native_default_table_sort().unwrap(),
            grid_density: host.read_native_grid_density().unwrap(),
            grid_alternating_rows: host.read_native_grid_alternating_rows().unwrap(),
            grid_row_numbers: host.read_native_grid_row_numbers().unwrap(),
            grid_auto_hide_scrollbar: host.read_native_grid_auto_hide_scrollbar().unwrap(),
        }
    }

    let nondefault = TableDataPreferences {
        row_count_mode: RowCountMode::None,
        row_count_estimate_threshold: 0,
        default_table_sort: DefaultTableSort::PrimaryKeyDesc,
        grid_density: GridDensity::Compact,
        grid_alternating_rows: false,
        grid_row_numbers: false,
        grid_auto_hide_scrollbar: true,
    };
    let fixtures = [
        (
            serde_json::json!({"future": 17}),
            TableDataPreferences::default(),
        ),
        (
            serde_json::json!({
                "rowCountMode": "future-mode",
                "rowCountEstimateThreshold": -42,
                "defaultTableSort": [], "gridDensity": "future-density",
                "gridAlternatingRows": "false", "gridRowNumbers": 0,
                "gridAutoHideScrollbar": null, "future": {"keep": true}
            }),
            TableDataPreferences::default(),
        ),
        (
            serde_json::json!({
                "rowCountMode": "none", "rowCountEstimateThreshold": 0,
                "defaultTableSort": "primaryKeyDesc", "gridDensity": "compact",
                "gridAlternatingRows": false, "gridRowNumbers": false,
                "gridAutoHideScrollbar": true, "future": {"keep": true}
            }),
            nondefault,
        ),
    ];
    for (document, expected) in fixtures {
        let dir = tempfile::tempdir().unwrap();
        let path = write_settings(dir.path(), &document);
        let before = std::fs::read(&path).unwrap();
        let mut host = adapter(dir.path());
        assert_eq!(
            host.read_native_table_data_preferences(),
            Some(Ok(expected))
        );
        assert_eq!(scalars(&host), expected);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        host.write_native_grid_density(GridDensity::Relaxed)
            .unwrap();
        host.write_native_grid_row_numbers(!expected.grid_row_numbers)
            .unwrap();
        let updated = TableDataPreferences {
            grid_density: GridDensity::Relaxed,
            grid_row_numbers: !expected.grid_row_numbers,
            ..expected
        };
        assert_eq!(host.read_native_table_data_preferences(), Some(Ok(updated)));
        assert_eq!(scalars(&host), updated);
        let saved = std::fs::read(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(stored["future"], document["future"]);
        drop(host);
        let reopened = adapter(dir.path());
        assert_eq!(
            reopened.read_native_table_data_preferences(),
            Some(Ok(updated))
        );
        assert_eq!(scalars(&reopened), updated);
        assert_eq!(std::fs::read(&path).unwrap(), saved);
    }
}
