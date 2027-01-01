//! Compare the two existing presentation paths using the same real bundled
//! timestamp registry and the actual Native presenter. No mock renderer.
use super::{dialog_plan, timestamp_presenter};
use crate::support::value_presentation::{
    column_presentation::{self as shared, ComputeColumnPresentationPreviewInput},
    contracts::{ColumnPresentationOverride, VersionedPresentationConfig},
    presentation_plan::{
        self as runtime, BuildColumnPresentationPlansInput, ColumnPresentationStatus,
        PresentationEnvironmentSnapshot, ValuePresentationSnapshot,
    },
    register_bundled_contributions::register_bundled_value_presentation_contributions,
    registry::ValuePresentationRegistry,
    timestamp_contribution::{TIMESTAMP_CONTRIBUTION_CONFIG_VERSION, TIMESTAMP_CONTRIBUTION_ID},
    value_presentation_rules::{validate_value_presentation_rule, ValuePresentationRuleValidation},
};
use serde_json::{json, Value};

fn registry() -> ValuePresentationRegistry {
    let mut registry = ValuePresentationRegistry::new();
    register_bundled_value_presentation_contributions(&mut registry);
    registry
}

fn source() -> dialog_plan::ColumnSource {
    dialog_plan::ColumnSource {
        connection_id: "fixture".into(),
        database: Some("db".into()),
        namespace: Some("public".into()),
        table: "events".into(),
    }
}

fn native() -> Value {
    json!({"interpretation":{"kind":"native"},"format":"iso-tz",
        "displayTimeZone":{"kind":"utc"}})
}

fn milliseconds() -> Value {
    json!({"interpretation":{"kind":"unix","unit":"milliseconds"},"format":"iso-tz",
        "displayTimeZone":{"kind":"iana","name":"Asia/Shanghai"}})
}

fn snapshot(options: Value) -> ValuePresentationSnapshot {
    let mut snapshot = ValuePresentationSnapshot::default_snapshot(
        PresentationEnvironmentSnapshot::new("en-US", "Asia/Shanghai"),
    );
    snapshot
        .enabled_renderer_ids
        .push(TIMESTAMP_CONTRIBUTION_ID.into());
    snapshot.configs.insert(
        TIMESTAMP_CONTRIBUTION_ID.into(),
        VersionedPresentationConfig {
            config_version: TIMESTAMP_CONTRIBUTION_CONFIG_VERSION,
            config: options,
        },
    );
    snapshot
}

fn compare_preview(
    candidate: &ColumnPresentationOverride,
    ty: &str,
    column_name: &str,
    source: Option<&dialog_plan::ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    sample: Value,
    registry: &ValuePresentationRegistry,
) {
    let column = dialog_plan::PresentationPlanColumn {
        name: column_name.into(),
        data_type: Some(ty.into()),
        hints: None,
    };
    let presenter = timestamp_presenter();
    let before = snapshot.clone();
    let old = dialog_plan::compute_column_presentation_preview(
        candidate,
        &column,
        source,
        snapshot,
        sample.clone(),
        registry,
        Some(&presenter),
    );
    let canonical =
        shared::compute_column_presentation_preview(&ComputeColumnPresentationPreviewInput {
            candidate,
            column: runtime::PresentationPlanColumn {
                name: column_name,
                data_type: Some(ty),
                hints: None,
                cell_type: None,
            },
            source: source.map(|s| s.base()),
            snapshot,
            environment: snapshot.environment.borrowed(),
            sample_value: sample,
            registry,
        });
    assert_eq!(
        old, canonical,
        "candidate {candidate:?}, declared type {ty}"
    );
    assert_eq!(
        snapshot, &before,
        "preview does not alter persisted or other overrides"
    );
}

fn custom(options: Value) -> ColumnPresentationOverride {
    ColumnPresentationOverride::Custom {
        renderer_id: TIMESTAMP_CONTRIBUTION_ID.into(),
        options,
    }
}

#[test]
fn actual_bundled_registry_raw_inherit_and_custom_previews_match_exact_results() {
    let registry = registry();
    let source = source();
    let mut enabled = snapshot(native());
    // Inherit must ignore the old per-column override, not accidentally
    // preview that stored value. Another column override must survive.
    enabled.overrides.insert(
        dialog_plan::column_override_key(&source, "sample"),
        ColumnPresentationOverride::Raw,
    );
    enabled.overrides.insert(
        dialog_plan::column_override_key(&source, "other"),
        custom(milliseconds()),
    );
    let candidates = [
        ColumnPresentationOverride::Inherit,
        ColumnPresentationOverride::Raw,
        custom(native()),
        custom(milliseconds()),
        custom(json!({"format":"invalid"})),
        ColumnPresentationOverride::Custom {
            renderer_id: "unregistered-fixture".into(),
            options: native(),
        },
    ];
    let samples = [
        ("TIMESTAMPTZ", json!("2026-01-15T14:30:00Z")),
        ("DATETIME", json!("2026-01-15 14:30:00")),
        ("DATE", json!("2026-01-15")),
        ("TIME", json!("14:30:00")),
        ("BIGINT", json!(1705316400000i64)),
        ("BIGINT", json!(i64::MAX)),
        ("BIGINT", json!(i64::MAX.to_string())),
        ("TEXT", json!("")),
        ("TIMESTAMPTZ", Value::Null),
        ("BOOLEAN", json!(true)),
    ];
    let mut disabled = enabled.clone();
    disabled.enabled_renderer_ids.clear();
    let mut missing_config = enabled.clone();
    missing_config.configs.clear();
    for collection in [&enabled, &disabled, &missing_config] {
        for candidate in &candidates {
            for (ty, sample) in &samples {
                for current_source in [Some(&source), None] {
                    compare_preview(
                        candidate,
                        ty,
                        "sample",
                        current_source,
                        collection,
                        sample.clone(),
                        &registry,
                    );
                }
            }
        }
    }
    let absent = ValuePresentationRegistry::new();
    for candidate in &candidates {
        compare_preview(
            candidate,
            "TIMESTAMPTZ",
            "sample",
            Some(&source),
            &enabled,
            json!("2026-01-15T14:30:00Z"),
            &absent,
        );
    }
}

#[test]
fn actual_bundled_inherit_preview_matches_rule_after_removing_only_its_override() {
    let registry = registry();
    let source = source();
    let mut enabled = snapshot(native());
    enabled.overrides.insert(
        dialog_plan::column_override_key(&source, "epoch"),
        ColumnPresentationOverride::Raw,
    );
    enabled.overrides.insert(
        dialog_plan::column_override_key(&source, "other"),
        custom(native()),
    );
    let ValuePresentationRuleValidation::Ok(rule) = validate_value_presentation_rule(&json!({
        "name":"epoch-rule", "enabled":true, "match":{"column":{"kind":"exact","value":"epoch"}},
        "options":milliseconds(),
    })) else {
        panic!("valid stored rule fixture")
    };
    enabled.rules.push(*rule);
    let sample = json!(1705316400000i64);
    compare_preview(
        &ColumnPresentationOverride::Inherit,
        "BIGINT",
        "epoch",
        Some(&source),
        &enabled,
        sample.clone(),
        &registry,
    );
    let stripped = shared::snapshot_without_column_override(&enabled, Some(source.base()), "epoch");
    let current = dialog_plan::build_column_presentation_plan(
        &dialog_plan::PresentationPlanColumn {
            name: "epoch".into(),
            data_type: Some("BIGINT".into()),
            hints: None,
        },
        Some(&source),
        &stripped,
        &registry,
        Some(&timestamp_presenter()),
    );
    let plans = runtime::build_column_presentation_plans(
        &BuildColumnPresentationPlansInput {
            columns: vec![runtime::PresentationPlanColumn {
                name: "epoch",
                data_type: Some("BIGINT"),
                hints: None,
                cell_type: None,
            }],
            source: Some(source.with_column("epoch")),
            snapshot: &stripped,
        },
        &registry,
    );
    let canonical = &plans[0];
    assert_eq!(current.matched_rule_name(), Some("epoch-rule"));
    assert_eq!(canonical.matched_rule_name(), current.matched_rule_name());
    assert_eq!(canonical.status(), current.status());
    assert_eq!(canonical.renderer_id(), current.renderer_id());
    assert_eq!(canonical.reason(), current.reason());
    assert_eq!(canonical.status(), ColumnPresentationStatus::Ready);
    assert_eq!(canonical.present(&sample), current.present(&sample));
    assert!(matches!(
        canonical.present(&sample),
        crate::support::value_presentation::contracts::PresentationResult::Text { text, .. }
        if text == "2024-01-15T19:00:00+08:00"
    ));
    assert_eq!(enabled.overrides.len(), 2);
    assert_eq!(stripped.overrides.len(), 1);
}

#[test]
fn actual_bundled_invalid_global_config_preserves_reason_but_plan_status_differs() {
    let registry = registry();
    let source = source();
    let malformed = snapshot(json!({"format":"invalid"}));
    let sample = json!("2026-01-15T14:30:00Z");
    let current = dialog_plan::build_column_presentation_plan(
        &dialog_plan::PresentationPlanColumn {
            name: "sample".into(),
            data_type: Some("TIMESTAMPTZ".into()),
            hints: None,
        },
        Some(&source),
        &malformed,
        &registry,
        Some(&timestamp_presenter()),
    );
    let plans = runtime::build_column_presentation_plans(
        &BuildColumnPresentationPlansInput {
            columns: vec![runtime::PresentationPlanColumn {
                name: "sample",
                data_type: Some("TIMESTAMPTZ"),
                hints: None,
                cell_type: None,
            }],
            source: Some(source.with_column("sample")),
            snapshot: &malformed,
        },
        &registry,
    );
    let canonical = &plans[0];
    // Existing distinct plan statuses on an intentionally malformed snapshot
    // are not declared equivalent. The prepared contribution rejects the
    // configuration at presentation time and the old preview rejects earlier.
    assert_eq!(current.status(), ColumnPresentationStatus::InvalidConfig);
    assert_eq!(canonical.status(), ColumnPresentationStatus::Ready);
    assert_eq!(current.present(&sample), canonical.present(&sample));
    assert_eq!(
        current.present(&sample),
        crate::support::value_presentation::contracts::PresentationResult::unchanged(
            "invalid-config"
        )
    );
    compare_preview(
        &ColumnPresentationOverride::Inherit,
        "TIMESTAMPTZ",
        "sample",
        Some(&source),
        &malformed,
        sample,
        &registry,
    );
}
