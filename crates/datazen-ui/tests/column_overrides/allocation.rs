//! Actual single-column save must not clone the large untouched settings.
//! During the verified before/after optimization the former fragment allocated
//! 3,611,929 bytes vs 3,104 for this actual path; no old implementation is kept.
//! No claim about whole UI frame or Host I/O performance.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}
struct Count;
fn record(bytes: usize) {
    if MEASURE.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCS.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ = BYTES.try_with(|count| count.set(count.get().saturating_add(bytes)));
    }
}
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;

fn measured<T>(run: impl FnOnce() -> T) -> (T, usize, usize) {
    ALLOCS.with(|v| v.set(0));
    BYTES.with(|v| v.set(0));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MEASURE.with(|v| v.set(false));
        }
    }
    MEASURE.with(|v| v.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    (result, ALLOCS.with(Cell::get), BYTES.with(Cell::get))
}

#[test]
fn actual_presentation_cache_key_hit_does_not_recreate_key() {
    use datazen_ui::support::value_presentation::contracts::ColumnSource;
    use datazen_ui::support::value_presentation::presentation_plan::{
        compute_presentation_plan_cache_key, PresentationPlanCacheKeyInput, PresentationPlanColumn,
    };

    // Same warmed source/config/locale and 200 columns, as in the live
    // hook's cache hit. Prepare the input and the previous key outside
    // measurement. The verified old implementation used 22,859 allocations
    // and 516,880 bytes on this identical input/previous-key comparison.
    // Measure only the live borrowed match, not grid polling, input Vec
    // construction, a cold key build, or renderer/plan execution.
    let names: Vec<_> = (0..200)
        .map(|i| format!("fixture_column_{i:03}_long_name"))
        .collect();
    let columns = names
        .iter()
        .enumerate()
        .map(|(i, name)| PresentationPlanColumn {
            name,
            data_type: match i % 5 {
                0 => Some("timestamptz"),
                1 => Some("numeric(12,2)"),
                2 => Some("text"),
                3 => None,
                _ => Some(""),
            },
            cell_type: None,
            hints: None,
        })
        .collect();
    let input = PresentationPlanCacheKeyInput {
        source: Some(ColumnSource {
            connection_id: "fixture-connection",
            database: Some(""),
            namespace: None,
            table: "fixture_table",
            column: "",
        }),
        columns,
        config_revision: 11,
        contribution_revision: 3,
        locale: "en-US",
        local_time_zone: "Asia/Shanghai",
        columns_revision: None,
    };
    let previous = compute_presentation_plan_cache_key(&input);
    let (equal, count, bytes) = measured(|| black_box(previous.matches(black_box(&input))));
    assert!(equal, "the real warmed key must not invalidate the plan");
    eprintln!("actual typed presentation key hit (200 columns): {count} allocations/{bytes} bytes");
    assert_eq!(
        (count, bytes),
        (0, 0),
        "the implicit-metadata cache hit must not allocate"
    );
}

#[test]
fn saving_one_column_does_not_clone_large_untouched_settings() {
    let source = source_base();
    let column = "epoch_ms";
    let override_value = ColumnPresentationOverride::Raw;
    let mut stored =
        datazen_ui::support::value_presentation::settings::default_value_presentation_settings();
    stored
        .extra
        .insert("largeUntouched".into(), json!("x".repeat(256 * 1024)));
    stored.column_overrides = Some(
        (0..199)
            .map(|i| (key_for(&format!("other-{i}")), custom_ms()))
            .collect(),
    );
    let mut session = ColumnPresentationSession::new();
    let mut payload = None;
    // Actual production save including validation, optimistic session write,
    // direct validated override serialization and success cleanup. No Host I/O
    // is included in this local allocation measurement.
    let (_, new_allocs, new_bytes) = measured(|| {
        let mut persist = |validated: &ColumnPresentationOverride| {
            payload = Some(serde_json::to_value(validated).map_err(|_| ())?);
            Ok(())
        };
        let mut input = SaveColumnOverrideInput {
            stored: &stored,
            source: Some(source),
            column_name: column,
            override_value: &override_value,
            session: &mut session,
            persist: &mut persist,
        };
        datazen_ui::support::value_presentation::column_overrides::save_column_override(&mut input)
            .unwrap();
    });
    assert_eq!(payload, Some(json!({"mode":"raw"})));
    assert!(session.state().overrides.is_empty());
    eprintln!("single-column edit actual helper: {new_allocs} allocations/{new_bytes} bytes");
    assert!(
        new_bytes < 128 * 1024,
        "the actual save must not clone even once the 256KiB untouched field"
    );
}

#[test]
fn actual_settings_receipts_and_dirty_save_do_not_copy_the_untouched_document() {
    use datazen_ui::support::value_presentation::timestamp_config::FormatSerde;
    use datazen_ui::views::value_presentation_settings_section::ValuePresentationSettingsSectionState;
    use std::rc::Rc;

    let mut stored =
        datazen_ui::support::value_presentation::settings::default_value_presentation_settings();
    stored.extra.insert(
        "largeUntouched".into(),
        json!({"value":"x".repeat(256 * 1024), "zero":-0.0}),
    );
    let stored = Rc::new(stored);
    let equal = Rc::new(stored.as_ref().clone());
    let mut changed = stored.as_ref().clone();
    changed.extra.get_mut("largeUntouched").unwrap()["zero"] = json!(0.0);
    let changed = Rc::new(changed);

    let (mut section, mount_count, mount_bytes) =
        measured(|| ValuePresentationSettingsSectionState::new(Rc::clone(&stored)));
    assert!(Rc::ptr_eq(&section.stored, &stored));
    section.set_format(FormatSerde::Locale);
    let (_, equal_count, equal_bytes) = measured(|| section.note_stored(Rc::clone(&equal)));
    assert!(Rc::ptr_eq(&section.stored, &equal));
    assert!(!section.external_update);
    let (_, conflict_count, conflict_bytes) = measured(|| section.note_stored(Rc::clone(&changed)));
    assert!(Rc::ptr_eq(&section.stored, &changed));
    assert!(section.external_update);
    assert!(section.is_dirty());
    let (update, save_count, save_bytes) = measured(|| section.begin_save(None));
    let update = update.expect("actual narrow save command");
    assert!(update.timestamp_renderer.is_some());
    assert_eq!(update.rules, None);
    assert_eq!(update.column_override, None);

    for (phase, count, bytes) in [
        ("mount", mount_count, mount_bytes),
        ("equal receipt", equal_count, equal_bytes),
        ("dirty conflicting receipt", conflict_count, conflict_bytes),
        ("dirty save command", save_count, save_bytes),
    ] {
        eprintln!("settings snapshot {phase}: {count} allocations/{bytes} bytes");
        assert!(
            bytes < 128 * 1024,
            "{phase} must not copy even once the 256KiB untouched document"
        );
    }
}

#[test]
fn actual_owned_settings_parser_moves_opaque_payloads_and_does_not_clone_rule_array() {
    use datazen_ui::support::value_presentation::settings::parse_stored_value_presentation_settings;
    let raw_key = key_for("actual_column");
    let input = json!({
        "unknownZ": {"opaque": "z".repeat(256 * 1024), "zero": -0.0},
        "version": 1,
        "renderers": {
            "unknown.renderer": {
                "enabled": false,
                "options": {"opaque": "r".repeat(256 * 1024), "zero": -0.0, "order": {"y": 2, "x": 1}},
                "ignoredRendererProperty": true
            },
            "invalid.renderer": ["not an object"],
        },
        "rules": [
            {
                "name": "valid",
                "enabled": true,
                "match": {"column": {"kind": "exact", "value": "actual_column"}},
                "options": {"interpretation": {"kind": "native"}, "format": "iso", "displayTimeZone": {"kind": "utc"}}
            },
            {"name": "invalid name", "unused": "q".repeat(256 * 1024)}
        ],
        "unknownA": [1, null, {"other": "retained"}],
        "columnOverrides": {raw_key.clone(): {"mode": "raw"}}
    });
    let extra_pointer = input["unknownZ"]["opaque"].as_str().unwrap().as_ptr();
    let renderer_pointer = input["renderers"]["unknown.renderer"]["options"]["opaque"]
        .as_str()
        .unwrap()
        .as_ptr();
    let expected_renderer =
        serde_json::to_string(&input["renderers"]["unknown.renderer"]["options"]).unwrap();
    let expected_extra = serde_json::to_string(&input["unknownZ"]).unwrap();
    let expected_extra_order: Vec<_> = input
        .as_object()
        .unwrap()
        .keys()
        .filter(|key| key.starts_with("unknown"))
        .cloned()
        .collect();

    let (parsed, count, bytes) = measured(|| parse_stored_value_presentation_settings(input));
    assert_eq!(parsed.version, 1);
    assert_eq!(parsed.renderers.len(), 1);
    let renderer = &parsed.renderers["unknown.renderer"];
    assert!(!renderer.enabled);
    assert_eq!(
        renderer.options["opaque"].as_str().unwrap().as_ptr(),
        renderer_pointer
    );
    assert_eq!(
        serde_json::to_string(&renderer.options).unwrap(),
        expected_renderer
    );
    assert_eq!(
        parsed.extra["unknownZ"]["opaque"]
            .as_str()
            .unwrap()
            .as_ptr(),
        extra_pointer
    );
    assert_eq!(
        serde_json::to_string(&parsed.extra["unknownZ"]).unwrap(),
        expected_extra
    );
    assert_eq!(
        parsed.extra["unknownA"],
        json!([1, null, {"other":"retained"}])
    );
    assert_eq!(
        parsed.extra.keys().cloned().collect::<Vec<_>>(),
        expected_extra_order
    );
    let rules = parsed.rules.unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].name, "valid");
    assert_eq!(
        parsed.column_overrides.unwrap().get(&raw_key),
        Some(&ColumnPresentationOverride::Raw)
    );

    eprintln!("owned settings parser: {count} allocations/{bytes} bytes");
    assert!(
        bytes < 128 * 1024,
        "the parser must not clone any of the three 256KiB receipt fragments"
    );
}

#[test]
fn session_merge_consumes_the_persisted_snapshot_without_clone_of_unrelated_configs() {
    use datazen_ui::support::value_presentation::contracts::VersionedPresentationConfig;
    use datazen_ui::support::value_presentation::presentation_plan::ValuePresentationSnapshot;
    let mut snapshot = ValuePresentationSnapshot::default();
    snapshot.revision = 8;
    snapshot.configs.insert(
        "opaque.renderer".into(),
        VersionedPresentationConfig {
            config_version: 1,
            config: json!({"opaque": "x".repeat(256 * 1024)}),
        },
    );
    snapshot
        .overrides
        .insert(key_for("actual_column"), ColumnPresentationOverride::Raw);
    snapshot
        .overrides
        .insert(key_for("untouched"), ColumnPresentationOverride::Raw);
    let pointer = snapshot.configs["opaque.renderer"].config["opaque"]
        .as_str()
        .unwrap()
        .as_ptr();

    let mut session = ColumnPresentationSession::new();
    let (snapshot, count, bytes) = measured(|| session.apply_session_column_overrides(snapshot));
    assert_eq!(snapshot.revision, 8);
    assert_eq!(
        snapshot.configs["opaque.renderer"].config["opaque"]
            .as_str()
            .unwrap()
            .as_ptr(),
        pointer
    );
    eprintln!("session unchanged snapshot: {count} allocations/{bytes} bytes");
    assert_eq!(
        bytes, 0,
        "empty session returns the existing owned snapshot"
    );

    session.set_column_override(source_base(), "actual_column", &custom_ms());
    let (snapshot, count, bytes) = measured(|| session.apply_session_column_overrides(snapshot));
    assert_eq!(snapshot.revision, 9);
    assert_eq!(
        snapshot.overrides.get(&key_for("actual_column")),
        Some(&custom_ms())
    );
    assert_eq!(
        snapshot.overrides.get(&key_for("untouched")),
        Some(&ColumnPresentationOverride::Raw)
    );
    assert_eq!(
        snapshot.configs["opaque.renderer"].config["opaque"]
            .as_str()
            .unwrap()
            .as_ptr(),
        pointer
    );
    eprintln!("session changed snapshot: {count} allocations/{bytes} bytes");
    assert!(
        bytes < 128 * 1024,
        "only the live session entries may be copied"
    );

    // Even after previous edits bumped the session revision, a now-empty
    // session must not add its old revision or copy the receipt.
    session.clear_column_override(source_base(), "actual_column");
    let (snapshot, count, bytes) = measured(|| session.apply_session_column_overrides(snapshot));
    assert_eq!(snapshot.revision, 9);
    assert_eq!(
        snapshot.configs["opaque.renderer"].config["opaque"]
            .as_str()
            .unwrap()
            .as_ptr(),
        pointer
    );
    eprintln!("session cleared snapshot: {count} allocations/{bytes} bytes");
    assert_eq!(bytes, 0);
}
