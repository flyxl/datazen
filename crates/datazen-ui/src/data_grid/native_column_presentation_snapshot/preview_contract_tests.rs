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

fn inherited_fixture(
    other_overrides: usize,
) -> (
    dialog_plan::ColumnSource,
    ValuePresentationSnapshot,
    crate::components::data_table::column_presentation_dialog_state::ColumnPresentationDialogState,
    Value,
) {
    use crate::components::data_table::column_presentation_dialog::PresentationMode;
    use crate::components::data_table::column_presentation_dialog_state::{
        ColumnPresentationDialogConfig, ColumnPresentationDialogState, ColumnPresentationDraftPatch,
    };
    let source = source();
    let mut snapshot = snapshot(native());
    for i in 0..other_overrides {
        let name = format!("independent-{i}");
        snapshot.overrides.insert(
            dialog_plan::column_override_key(&source, &name),
            custom(native()),
        );
    }
    snapshot.overrides.insert(
        dialog_plan::column_override_key(&source, "epoch"),
        ColumnPresentationOverride::Raw,
    );
    let ValuePresentationRuleValidation::Ok(rule) = validate_value_presentation_rule(&json!({
        "name":"epoch-rule", "enabled":true, "match":{"column":{"kind":"exact","value":"epoch"}},
        "options":milliseconds(),
    })) else {
        panic!("valid stored timestamp rule fixture")
    };
    snapshot.rules.push(*rule);
    let sample = json!(1705316400000i64);
    let mut config = ColumnPresentationDialogConfig::new("epoch");
    config.column_type = Some("BIGINT".into());
    config.source = Some(source.clone());
    config.sample_value = Some(sample.clone());
    let mut state = ColumnPresentationDialogState::new(config);
    state.open_dialog(&snapshot);
    state.update_draft(ColumnPresentationDraftPatch {
        mode: Some(PresentationMode::Inherit),
        ..ColumnPresentationDraftPatch::default()
    });
    (source, snapshot, state, sample)
}

#[test]
fn borrowed_inherited_plan_matches_exact_prior_cloned_snapshot() {
    let registry = registry();
    let presenter = timestamp_presenter();
    for count in [25, 500, 5000] {
        let (source, snapshot, state, sample) = inherited_fixture(count);
        let untouched = snapshot.clone();
        let column = state.plan_column();
        // Exact prior dialog path: clone snapshot, remove only its key,
        // create the current plan and render through the real Native callback.
        let old_snapshot =
            shared::snapshot_without_column_override(&snapshot, Some(source.base()), "epoch");
        let old = dialog_plan::build_column_presentation_plan(
            &column,
            Some(&source),
            &old_snapshot,
            &registry,
            Some(&presenter),
        );
        let borrowed = state.current_plan(&snapshot, &registry, Some(&presenter));
        assert_eq!(borrowed.status(), old.status());
        assert_eq!(borrowed.renderer_id(), old.renderer_id());
        assert_eq!(borrowed.matched_rule_name(), old.matched_rule_name());
        assert_eq!(borrowed.reason(), old.reason());
        assert_eq!(borrowed.present(&sample), old.present(&sample));
        assert_eq!(borrowed.status(), ColumnPresentationStatus::Ready);
        assert_eq!(borrowed.matched_rule_name(), Some("epoch-rule"));
        assert_eq!(
            state.preview(&snapshot, &registry, Some(&presenter)),
            shared::map_presentation_result(old.present(&sample), sample.clone())
        );
        assert_eq!(
            state.effective_source_label(&borrowed),
            state.effective_source_label(&old)
        );

        // Canonical old clone + one-element plan list against its current
        // direct borrowed single-plan preview, with the unchanged contribution.
        let column = runtime::PresentationPlanColumn {
            name: "epoch",
            data_type: Some("BIGINT"),
            hints: None,
            cell_type: None,
        };
        let canonical_old = runtime::build_column_presentation_plans(
            &BuildColumnPresentationPlansInput {
                columns: vec![column],
                source: Some(source.with_column("epoch")),
                snapshot: &old_snapshot,
            },
            &registry,
        );
        let candidate = ColumnPresentationOverride::Inherit;
        let canonical_now =
            shared::compute_column_presentation_preview(&ComputeColumnPresentationPreviewInput {
                candidate: &candidate,
                column,
                source: Some(source.base()),
                snapshot: &snapshot,
                environment: snapshot.environment.borrowed(),
                sample_value: sample.clone(),
                registry: &registry,
            });
        assert_eq!(
            canonical_now,
            shared::map_presentation_result(canonical_old[0].present(&sample), sample.clone())
        );
        assert_eq!(
            snapshot, untouched,
            "other overrides and original settings unchanged"
        );
        assert_eq!(old_snapshot.overrides.len(), count);
    }
}

#[test]
#[ignore = "explicit same-build clone-versus-borrowed plan microbenchmark; not a UI frame gate"]
fn measure_inherited_plan_without_snapshot_clone() {
    use std::{
        hint::black_box,
        time::{Duration, Instant},
    };
    fn median(mut run: impl FnMut()) -> Duration {
        let mut samples = [Duration::ZERO; 7];
        for sample in &mut samples {
            let start = Instant::now();
            run();
            *sample = start.elapsed();
        }
        samples.sort_unstable();
        samples[3]
    }
    let registry = registry();
    let presenter = timestamp_presenter();
    for count in [25, 500, 5000] {
        let (source, snapshot, state, sample) = inherited_fixture(count);
        let old_snapshot =
            shared::snapshot_without_column_override(&snapshot, Some(source.base()), "epoch");
        let old = dialog_plan::build_column_presentation_plan(
            &state.plan_column(),
            Some(&source),
            &old_snapshot,
            &registry,
            Some(&presenter),
        );
        assert_eq!(
            state
                .current_plan(&snapshot, &registry, Some(&presenter))
                .present(&sample),
            old.present(&sample)
        );
        let before = median(|| {
            let stripped = shared::snapshot_without_column_override(
                black_box(&snapshot),
                Some(source.base()),
                "epoch",
            );
            let plan = dialog_plan::build_column_presentation_plan(
                &state.plan_column(),
                Some(&source),
                &stripped,
                &registry,
                Some(&presenter),
            );
            black_box(plan.present(black_box(&sample)));
        });
        let after = median(|| {
            let plan = state.current_plan(black_box(&snapshot), &registry, Some(&presenter));
            black_box(plan.present(black_box(&sample)));
        });
        println!(
            "other_overrides={count} before_median_us={:.3} after_median_us={:.3}",
            before.as_secs_f64() * 1e6,
            after.as_secs_f64() * 1e6
        );
    }
}
