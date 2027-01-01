//! Actual column override parsing, save admission and optimistic session
//! behavior. The host/Core owns fresh-document storage merging and its tests.

use std::collections::BTreeMap;

use serde_json::json;

use datazen_ui::support::value_presentation::column_overrides::{
    validate_stored_column_overrides, SaveColumnOverrideInput, SaveColumnOverrideReason,
    MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES,
};
use datazen_ui::support::value_presentation::column_presentation::ColumnSourceBase;
use datazen_ui::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use datazen_ui::support::value_presentation::contracts::ColumnPresentationOverride;
use datazen_ui::support::value_presentation::presentation_plan::column_override_key;
use datazen_ui::support::value_presentation::settings::{
    StoredRendererSettings, StoredValuePresentationSettings,
};

fn source_base() -> ColumnSourceBase<'static> {
    ColumnSourceBase {
        connection_id: "conn-1",
        database: Some("shop"),
        namespace: Some("public"),
        table: "orders",
    }
}

fn native_utc_iso() -> serde_json::Value {
    json!({
        "interpretation": { "kind": "native" },
        "format": "iso",
        "displayTimeZone": { "kind": "utc" },
    })
}

fn custom_ms() -> ColumnPresentationOverride {
    ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_string(),
        options: json!({
            "interpretation": { "kind": "unix", "unit": "milliseconds" },
            "format": "iso-tz",
            "displayTimeZone": { "kind": "iana", "name": "Asia/Shanghai" },
        }),
    }
}

fn custom_seconds() -> ColumnPresentationOverride {
    ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_string(),
        options: json!({
            "interpretation": { "kind": "unix", "unit": "seconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
        }),
    }
}

fn key_for(column: &str) -> String {
    column_override_key(&source_base().with_column(column))
}

fn stored_with_overrides(
    overrides: Vec<(String, ColumnPresentationOverride)>,
) -> StoredValuePresentationSettings {
    let mut renderers = BTreeMap::new();
    renderers.insert(
        "datazen.timestamp".to_string(),
        StoredRendererSettings {
            enabled: true,
            options: native_utc_iso(),
        },
    );
    StoredValuePresentationSettings {
        version: 1,
        renderers,
        rules: None,
        column_overrides: Some(overrides.into_iter().collect()),
        extra: serde_json::Map::new(),
    }
}

// ---------------------------------------------------------------------------
// validateStoredColumnOverrides
// ---------------------------------------------------------------------------

#[test]
fn stored_parse_keeps_valid_raw_and_custom_entries() {
    let input = json!({
        key_for("epoch_ms"): { "mode": "raw" },
        key_for("created_at"): custom_ms(),
    });
    let mut expected = BTreeMap::new();
    expected.insert(key_for("epoch_ms"), ColumnPresentationOverride::Raw);
    expected.insert(key_for("created_at"), custom_ms());
    assert_eq!(validate_stored_column_overrides(&input), expected);
}

#[test]
fn stored_parse_returns_empty_for_non_objects() {
    for bad in [
        json!(null),
        json!("x"),
        json!(42),
        json!(true),
        json!([]),
        json!(["a"]),
    ] {
        assert!(
            validate_stored_column_overrides(&bad).is_empty(),
            "input {bad}"
        );
    }
}

#[test]
fn stored_parse_drops_malformed_keys() {
    let input = json!({
        "not-a-key": { "mode": "raw" },
        r#"["conn-1"]"#: { "mode": "raw" },
        r#"["conn-1","shop","public","orders"]"#: { "mode": "raw" },
        r#"[1,"shop","public","orders","c"]"#: { "mode": "raw" },
        r#"[null,"shop","public","orders","c"]"#: { "mode": "raw" },
        key_for("epoch_ms"): { "mode": "raw" },
    });
    let parsed = validate_stored_column_overrides(&input);
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed.get(&key_for("epoch_ms")),
        Some(&ColumnPresentationOverride::Raw)
    );
}

#[test]
fn stored_parse_drops_invalid_overrides_and_inherit() {
    let input = json!({
        key_for("a"): { "mode": "inherit" },
        key_for("b"): { "mode": "bogus" },
        key_for("c"): { "mode": "custom", "rendererId": "acme.other", "options": {} },
        key_for("d"): "not-an-object",
        key_for("e"): { "mode": "raw" },
    });
    let parsed = validate_stored_column_overrides(&input);
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed.get(&key_for("e")),
        Some(&ColumnPresentationOverride::Raw)
    );
}

#[test]
fn stored_parse_caps_at_max_entries() {
    assert_eq!(MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES, 200);
    let mut input = serde_json::Map::new();
    for i in 0..(MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES + 1) {
        input.insert(
            format!(r#"["conn-{i}","db","ns","t","c"]"#),
            json!({ "mode": "raw" }),
        );
    }
    let parsed = validate_stored_column_overrides(&serde_json::Value::Object(input));
    assert_eq!(parsed.len(), MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES);
}

// ---------------------------------------------------------------------------
// saveColumnOverride
// ---------------------------------------------------------------------------

/// Record the exact validated edit handed to persistence; no duplicate
/// document-merging implementation is used in this UI fixture.
struct SaveOutcome {
    result: Result<(), SaveColumnOverrideReason>,
    persisted: Option<ColumnPresentationOverride>,
}

fn run_save(
    stored: &StoredValuePresentationSettings,
    source: Option<ColumnSourceBase<'_>>,
    column_name: &str,
    override_value: &ColumnPresentationOverride,
    persist_fails: bool,
) -> (SaveOutcome, ColumnPresentationSession) {
    let mut session = ColumnPresentationSession::new();
    let mut persisted = None;
    let result = {
        let mut persist = |validated: &ColumnPresentationOverride| {
            persisted = Some(validated.clone());
            if persist_fails {
                Err(())
            } else {
                Ok(())
            }
        };
        let mut input = SaveColumnOverrideInput {
            stored,
            source,
            column_name,
            override_value,
            session: &mut session,
            persist: &mut persist,
        };
        datazen_ui::support::value_presentation::column_overrides::save_column_override(&mut input)
    };
    (SaveOutcome { result, persisted }, session)
}

#[test]
fn save_persists_and_clears_the_session_entry() {
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: BTreeMap::new(),
        rules: None,
        column_overrides: None,
        extra: serde_json::Map::new(),
    };
    let (outcome, session) = run_save(
        &stored,
        Some(source_base()),
        "epoch_ms",
        &ColumnPresentationOverride::Raw,
        false,
    );
    assert_eq!(outcome.result, Ok(()));
    assert!(outcome.persisted.is_some());
    assert_eq!(outcome.persisted, Some(ColumnPresentationOverride::Raw));
    // The session entry is cleared after success.
    assert!(session.state().overrides.is_empty());
}

#[test]
fn save_failure_keeps_the_session_entry() {
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: BTreeMap::new(),
        rules: None,
        column_overrides: None,
        extra: serde_json::Map::new(),
    };
    let (outcome, session) = run_save(&stored, Some(source_base()), "epoch_ms", &custom_ms(), true);
    assert_eq!(outcome.result, Err(SaveColumnOverrideReason::SaveFailed));
    assert_eq!(outcome.persisted, Some(custom_ms()));
    // The session entry survives: the user's fresh choice is not lost.
    assert_eq!(
        session.state().overrides.get(&key_for("epoch_ms")),
        Some(&custom_ms())
    );
}

#[test]
fn save_inherit_deletes_the_entry_and_clears_the_session() {
    let stored = stored_with_overrides(vec![
        (key_for("epoch_ms"), custom_ms()),
        (key_for("other"), ColumnPresentationOverride::Raw),
    ]);
    let (outcome, session) = run_save(
        &stored,
        Some(source_base()),
        "epoch_ms",
        &ColumnPresentationOverride::Inherit,
        false,
    );
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(outcome.persisted, Some(ColumnPresentationOverride::Inherit));
    assert!(session.state().overrides.is_empty());
}

#[test]
fn save_refusal_matrix_never_touches_persistence_or_session() {
    // no-source
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: BTreeMap::new(),
        rules: None,
        column_overrides: None,
        extra: serde_json::Map::new(),
    };
    let (outcome, session) = run_save(
        &stored,
        None,
        "epoch_ms",
        &ColumnPresentationOverride::Raw,
        false,
    );
    assert_eq!(outcome.result, Err(SaveColumnOverrideReason::NoSource));
    assert!(outcome.persisted.is_none());
    assert!(session.state().overrides.is_empty());

    // invalid override (illegal custom options; bogus modes fail at the
    // serde boundary independently of the actual save path)
    assert!(
        serde_json::from_value::<ColumnPresentationOverride>(json!({"mode":"bogus"})).is_err()
    );
    let invalid_custom = ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_string(),
        options: json!({
            "interpretation": { "kind": "unix" },
            "format": "iso-tz",
            "displayTimeZone": { "kind": "iana", "name": "Asia/Shanghai" },
        }),
    };
    let (outcome, session) = run_save(
        &stored,
        Some(source_base()),
        "epoch_ms",
        &invalid_custom,
        false,
    );
    assert_eq!(
        outcome.result,
        Err(SaveColumnOverrideReason::InvalidOverride)
    );
    assert!(outcome.persisted.is_none());
    assert!(session.state().overrides.is_empty());

    // unknown version
    let v99 = StoredValuePresentationSettings {
        version: 99,
        ..stored.clone()
    };
    let (outcome, session) = run_save(
        &v99,
        Some(source_base()),
        "epoch_ms",
        &ColumnPresentationOverride::Raw,
        false,
    );
    assert_eq!(
        outcome.result,
        Err(SaveColumnOverrideReason::UnknownVersion)
    );
    assert!(outcome.persisted.is_none());
    assert!(session.state().overrides.is_empty());
}

#[test]
fn save_refuses_new_entries_past_the_cap() {
    let mut overrides = BTreeMap::new();
    for i in 0..MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES {
        overrides.insert(
            format!(r#"["conn-{i}","db","ns","t","c"]"#),
            ColumnPresentationOverride::Raw,
        );
    }
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: BTreeMap::new(),
        rules: None,
        column_overrides: Some(overrides),
        extra: serde_json::Map::new(),
    };
    let new_source = ColumnSourceBase {
        connection_id: "conn-new",
        database: None,
        namespace: None,
        table: "t",
    };
    let (outcome, _session) = run_save(
        &stored,
        Some(new_source),
        "c",
        &ColumnPresentationOverride::Raw,
        false,
    );
    assert_eq!(
        outcome.result,
        Err(SaveColumnOverrideReason::TooManyOverrides)
    );
    assert!(outcome.persisted.is_none());
    let existing_source = ColumnSourceBase {
        connection_id: "conn-0",
        database: Some("db"),
        namespace: Some("ns"),
        table: "t",
    };
    let (replacement, session) = run_save(&stored, Some(existing_source), "c", &custom_ms(), false);
    assert_eq!(replacement.result, Ok(()));
    assert_eq!(replacement.persisted, Some(custom_ms()));
    assert!(session.state().overrides.is_empty());
}

#[test]
fn save_succeeds_without_persist_when_deleting_a_missing_entry() {
    let stored = StoredValuePresentationSettings {
        version: 1,
        renderers: BTreeMap::new(),
        rules: None,
        column_overrides: None,
        extra: serde_json::Map::new(),
    };
    let (outcome, _session) = run_save(
        &stored,
        Some(source_base()),
        "epoch_ms",
        &ColumnPresentationOverride::Inherit,
        false,
    );
    assert_eq!(outcome.result, Ok(()));
    assert!(outcome.persisted.is_none());
}

#[test]
fn save_clears_the_session_entry_on_no_change_t10_bug001() {
    let stored = stored_with_overrides(vec![(key_for("epoch_ms"), custom_ms())]);
    let (outcome, session) = run_save(
        &stored,
        Some(source_base()),
        "epoch_ms",
        &custom_ms(),
        false,
    );
    assert_eq!(outcome.result, Ok(()));
    // No change → no persistence write, but the optimistic session entry
    // must clear (a residual entry equal to the stored value would
    // inflate the merged snapshot revision).
    assert!(outcome.persisted.is_none());
    assert!(session.state().overrides.is_empty());
    assert_eq!(session.state().revision, 2, "set + clear both bump");
}

#[test]
fn cap_constant_is_pinned() {
    // The React suite pins this constant explicitly.
    assert_eq!(MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES, 200);
    assert_ne!(custom_ms(), custom_seconds());
}

#[path = "column_overrides/allocation.rs"]
mod allocation;
