
use std::cell::{Cell, RefCell};

use serde_json::{json, Value};

use datazen_ui::components::data_table::column_presentation_dialog::{
    draft_from_column_override, draft_to_column_override, draft_to_timestamp_options,
    global_timestamp_options_from_snapshot, is_interpretation_choice, is_output_format,
    is_source_time_zone_choice, is_time_zone_kind_choice, is_valid_iana_time_zone_name, problem,
    validate_column_presentation_draft, validate_column_presentation_override,
    validate_timestamp_options, ColumnPresentationDraft, ColumnPresentationOverride,
    InterpretationChoice, PresentationMode, PresentationSemanticKind, SourceTimeZoneChoice,
    TimeZoneKindChoice, TimeZoneSpec, TimestampInterpretation, TimestampOptions,
    TimestampOutputFormat, UnixUnit, ValuePresentationSnapshot, VersionedPresentationConfig,
    TIMESTAMP_CONTRIBUTION_ID,
};

fn known(name: &str) -> bool {
    matches!(name, "Asia/Shanghai" | "Europe/London")
}

fn draft() -> ColumnPresentationDraft {
    ColumnPresentationDraft {
        mode: PresentationMode::Custom,
        interpretation: InterpretationChoice::Native,
        format: TimestampOutputFormat::IsoTz,
        display_time_zone_kind: TimeZoneKindChoice::Local,
        display_iana_name: "Asia/Shanghai".to_owned(),
        source_time_zone_kind: SourceTimeZoneChoice::None,
        source_iana_name: "Asia/Shanghai".to_owned(),
    }
}

fn valid_options_json() -> Value {
    json!({
        "interpretation": { "kind": "unix", "unit": "milliseconds" },
        "format": "iso-tz",
        "displayTimeZone": { "kind": "local" },
    })
}

fn snapshot_with(config: Value) -> ValuePresentationSnapshot {
    let mut snapshot = ValuePresentationSnapshot::default();
    snapshot.configs.insert(
        TIMESTAMP_CONTRIBUTION_ID.to_owned(),
        VersionedPresentationConfig {
            config_version: 1,
            config,
        },
    );
    snapshot
}


#[test]
fn audit_iana_name_allows_the_full_charset() {
    for name in [
        "Asia/Shanghai",
        "america/new_york",
        "UTC",
        "Etc/GMT+5",
        "Etc/GMT-12",
        "A",
        "a-1_b/c+d",
    ] {
        assert!(is_valid_iana_time_zone_name(name), "{name} must be valid");
    }
}

#[test]
fn audit_iana_name_boundary_is_100_chars() {
    let exactly_100 = "A".repeat(100);
    assert!(is_valid_iana_time_zone_name(&exactly_100));
    let over_100 = "A".repeat(101);
    assert!(!is_valid_iana_time_zone_name(&over_100));
    let segmented = "Abc/".repeat(25);
    assert_eq!(segmented.len(), 100);
    assert!(is_valid_iana_time_zone_name(&segmented));
}

#[test]
fn audit_iana_name_rejects_whitespace_dot_and_non_ascii() {
    for name in [
        "",
        " ",
        "Asia/Shanghai ",
        " Asia/Shanghai",
        "Asia/Shang hai",
        "Asia\tShanghai",
        "Asia\nShanghai",
        "Asia.Shanghai",
        "Asia\\Shanghai",
        "Asia/Shanghai!",
        "Asia/上海",
        "Europe/Paris\u{00a0}",
    ] {
        assert!(
            !is_valid_iana_time_zone_name(name),
            "{name:?} must be invalid"
        );
    }
}


#[test]
fn audit_validate_options_rejects_non_objects_at_root() {
    for input in [
        Value::Null,
        json!("text"),
        json!(42),
        json!(true),
        json!([]),
        json!([{ "interpretation": { "kind": "native" } }]),
    ] {
        assert_eq!(
            validate_timestamp_options(&input),
            Err(vec![problem("", "expected an object")]),
            "input {input:?}"
        );
    }
}

#[test]
fn audit_validate_options_collects_missing_fields() {
    assert_eq!(
        validate_timestamp_options(&json!({ "format": "iso" })),
        Err(vec![
            problem("interpretation", "expected an object"),
            problem("displayTimeZone", "expected an object"),
        ])
    );
    assert_eq!(
        validate_timestamp_options(
            &json!({ "interpretation": null, "format": "iso", "displayTimeZone": null })
        ),
        Err(vec![
            problem("interpretation", "expected an object"),
            problem("displayTimeZone", "expected an object"),
        ])
    );
}

#[test]
fn audit_validate_options_rejects_bad_format_and_kind_together() {
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "sideways" },
            "format": "rfc3339",
            "displayTimeZone": { "kind": "local" },
        })),
        Err(vec![
            problem(
                "interpretation.kind",
                "expected \"native\", \"unix\" or \"text\""
            ),
            problem("format", "expected \"iso\", \"iso-tz\" or \"locale\""),
        ])
    );
}

#[test]
fn audit_validate_options_rejects_unit_on_native_and_text_verbatim() {
    for kind in ["native", "text"] {
        assert_eq!(
            validate_timestamp_options(&json!({
                "interpretation": { "kind": kind, "unit": "seconds" },
                "format": "iso",
                "displayTimeZone": { "kind": "utc" },
            })),
            Err(vec![problem(
                "interpretation.unit",
                format!("unknown field (\"{kind}\" interpretation has no unit)")
            )]),
            "kind {kind}"
        );
    }
}

#[test]
fn audit_validate_options_rejects_unix_without_unit_verbatim() {
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "unix" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
        })),
        Err(vec![problem(
            "interpretation.unit",
            "expected \"seconds\" or \"milliseconds\""
        )])
    );
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "unix", "unit": "nanoseconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
        })),
        Err(vec![problem(
            "interpretation.unit",
            "expected \"seconds\" or \"milliseconds\""
        )])
    );
}

#[test]
fn audit_validate_options_rejects_name_on_utc_and_local_verbatim() {
    for kind in ["utc", "local"] {
        assert_eq!(
            validate_timestamp_options(&json!({
                "interpretation": { "kind": "native" },
                "format": "iso",
                "displayTimeZone": { "kind": kind, "name": "Asia/Shanghai" },
            })),
            Err(vec![problem(
                "displayTimeZone.name",
                "unknown field (only \"iana\" carries a name)"
            )]),
            "kind {kind}"
        );
    }
}

#[test]
fn audit_validate_options_rejects_bad_iana_names_verbatim() {
    for display in [
        json!({ "kind": "iana" }),
        json!({ "kind": "iana", "name": 42 }),
        json!({ "kind": "iana", "name": "Asia/Shang hai" }),
        json!({ "kind": "iana", "name": "A".repeat(101) }),
        json!({ "kind": "iana", "name": "" }),
    ] {
        assert_eq!(
            validate_timestamp_options(&json!({
                "interpretation": { "kind": "native" },
                "format": "iso",
                "displayTimeZone": display,
            })),
            Err(vec![problem(
                "displayTimeZone.name",
                "expected a non-empty IANA time zone name without whitespace"
            )]),
            "display {display:?}"
        );
    }
}

#[test]
fn audit_validate_options_rejects_bad_zone_kind_verbatim() {
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "native" },
            "format": "iso",
            "displayTimeZone": { "kind": "mars" },
        })),
        Err(vec![problem(
            "displayTimeZone.kind",
            "expected \"utc\", \"local\" or \"iana\""
        )])
    );
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "native" },
            "format": "iso",
            "displayTimeZone": "local",
        })),
        Err(vec![problem("displayTimeZone", "expected an object")])
    );
}

#[test]
fn audit_validate_options_rejects_unknown_fields_at_every_level() {
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "native", "extra": 1 },
            "format": "iso",
            "displayTimeZone": { "kind": "local", "extra": 2 },
            "topExtra": true,
        })),
        Err(vec![
            problem("interpretation.extra", "unknown field"),
            problem("displayTimeZone.extra", "unknown field"),
            problem("topExtra", "unknown field"),
        ])
    );
}

#[test]
fn audit_validate_options_rejects_unix_with_source_zone_verbatim() {
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "unix", "unit": "seconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
            "sourceTimeZone": { "kind": "utc" },
        })),
        Err(vec![problem(
            "sourceTimeZone",
            "unix interpretation must not carry a source time zone"
        )])
    );
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "unix", "unit": "seconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
            "sourceTimeZone": { "kind": "mars" },
        })),
        Err(vec![
            problem(
                "sourceTimeZone.kind",
                "expected \"utc\", \"local\" or \"iana\""
            ),
            problem(
                "sourceTimeZone",
                "unix interpretation must not carry a source time zone"
            ),
        ])
    );
    assert_eq!(
        validate_timestamp_options(&json!({
            "interpretation": { "kind": "text" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
            "sourceTimeZone": null,
        })),
        Err(vec![problem("sourceTimeZone", "expected an object")])
    );
}

#[test]
fn audit_validate_options_returns_normalized_reconstruction() {
    let expected = TimestampOptions {
        interpretation: TimestampInterpretation::Unix {
            unit: UnixUnit::Milliseconds,
        },
        format: TimestampOutputFormat::IsoTz,
        display_time_zone: TimeZoneSpec::Local,
        source_time_zone: None,
    };
    assert_eq!(
        validate_timestamp_options(&valid_options_json()),
        Ok(expected.clone())
    );
    assert_eq!(expected.to_json(), valid_options_json());
    let with_source = json!({
        "interpretation": { "kind": "text" },
        "format": "locale",
        "displayTimeZone": { "kind": "iana", "name": "Europe/London" },
        "sourceTimeZone": { "kind": "iana", "name": "Asia/Shanghai" },
    });
    let expected = TimestampOptions {
        interpretation: TimestampInterpretation::Text,
        format: TimestampOutputFormat::Locale,
        display_time_zone: TimeZoneSpec::Iana {
            name: "Europe/London".to_owned(),
        },
        source_time_zone: Some(TimeZoneSpec::Iana {
            name: "Asia/Shanghai".to_owned(),
        }),
    };
    assert_eq!(
        validate_timestamp_options(&with_source),
        Ok(expected.clone())
    );
    assert_eq!(expected.to_json(), with_source);
}


#[test]
fn audit_validate_override_rejects_non_objects_and_bad_modes_verbatim() {
    for input in [Value::Null, json!("inherit"), json!([])] {
        assert_eq!(
            validate_column_presentation_override(&input),
            Err(vec![problem("", "expected an object")]),
            "input {input:?}"
        );
    }
    assert_eq!(
        validate_column_presentation_override(&json!({})),
        Err(vec![problem(
            "mode",
            "expected \"inherit\", \"raw\" or \"custom\""
        )])
    );
    assert_eq!(
        validate_column_presentation_override(&json!({ "mode": "CUSTOM" })),
        Err(vec![problem(
            "mode",
            "expected \"inherit\", \"raw\" or \"custom\""
        )])
    );
}

#[test]
fn audit_validate_override_inherit_and_raw_accept_nothing_else() {
    assert_eq!(
        validate_column_presentation_override(&json!({ "mode": "inherit" })),
        Ok(ColumnPresentationOverride::Inherit)
    );
    assert_eq!(
        validate_column_presentation_override(&json!({ "mode": "raw" })),
        Ok(ColumnPresentationOverride::Raw)
    );
    assert_eq!(
        validate_column_presentation_override(&json!({ "mode": "raw", "options": {} })),
        Err(vec![problem("options", "unknown field")])
    );
}

#[test]
fn audit_validate_override_rejects_bad_renderer_ids_verbatim() {
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": 42, "options": valid_options_json() })
        ),
        Err(vec![problem("rendererId", "expected a string")])
    );
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": "   ", "options": valid_options_json() })
        ),
        Err(vec![problem("rendererId", "must not be empty")])
    );
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": "datazen .timestamp", "options": valid_options_json() })
        ),
        Err(vec![problem("rendererId", "must not contain whitespace")])
    );
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": " datazen.timestamp ", "options": valid_options_json() })
        ),
        Ok(ColumnPresentationOverride::Custom {
            renderer_id: "datazen.timestamp".to_owned(),
            options: valid_options_json(),
        })
    );
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": "other.renderer", "options": { "bogus": true } })
        ),
        Err(vec![problem("rendererId", "unknown renderer")])
    );
}

#[test]
fn audit_validate_override_missing_options_reports_trailing_dot_path() {
    assert_eq!(
        validate_column_presentation_override(
            &json!({ "mode": "custom", "rendererId": "datazen.timestamp" })
        ),
        Err(vec![problem("options.", "expected an object")])
    );
}

#[test]
fn audit_validate_override_prefixes_option_problems() {
    assert_eq!(
        validate_column_presentation_override(&json!({
            "mode": "custom",
            "rendererId": "datazen.timestamp",
            "options": { "format": "rfc3339" },
        })),
        Err(vec![
            problem("options.interpretation", "expected an object"),
            problem(
                "options.format",
                "expected \"iso\", \"iso-tz\" or \"locale\""
            ),
            problem("options.displayTimeZone", "expected an object"),
        ])
    );
}

#[test]
fn audit_validate_override_rejects_unknown_top_level_fields_on_custom() {
    assert_eq!(
        validate_column_presentation_override(&json!({
            "mode": "custom",
            "rendererId": "datazen.timestamp",
            "options": valid_options_json(),
            "surprise": 1,
        })),
        Err(vec![problem("surprise", "unknown field")])
    );
}

#[test]
fn audit_validate_override_bad_renderer_id_skips_options_validation() {
    assert_eq!(
        validate_column_presentation_override(&json!({
            "mode": "custom",
            "rendererId": "bad id",
            "options": { "bogus": true },
        })),
        Err(vec![problem("rendererId", "must not contain whitespace")])
    );
}

#[test]
fn audit_validate_override_success_normalizes_options() {
    let expected = ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_owned(),
        options: valid_options_json(),
    };
    assert_eq!(
        validate_column_presentation_override(&json!({
            "mode": "custom",
            "rendererId": "datazen.timestamp",
            "options": valid_options_json(),
        })),
        Ok(expected.clone())
    );
    assert_eq!(
        expected.to_json(),
        json!({
            "mode": "custom",
            "rendererId": "datazen.timestamp",
            "options": valid_options_json(),
        })
    );
}


#[test]
fn audit_draft_options_builds_the_exact_struct() {
    let mut d = draft();
    d.interpretation = InterpretationChoice::Text;
    d.format = TimestampOutputFormat::Locale;
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "  Europe/London ".to_owned();
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "\tAsia/Shanghai\n".to_owned();
    assert_eq!(
        draft_to_timestamp_options(&d),
        TimestampOptions {
            interpretation: TimestampInterpretation::Text,
            format: TimestampOutputFormat::Locale,
            display_time_zone: TimeZoneSpec::Iana {
                name: "Europe/London".to_owned()
            },
            source_time_zone: Some(TimeZoneSpec::Iana {
                name: "Asia/Shanghai".to_owned()
            }),
        }
    );
    assert_eq!(
        draft_to_timestamp_options(&d).to_json(),
        json!({
            "interpretation": { "kind": "text" },
            "format": "locale",
            "displayTimeZone": { "kind": "iana", "name": "Europe/London" },
            "sourceTimeZone": { "kind": "iana", "name": "Asia/Shanghai" },
        })
    );
}

#[test]
fn audit_draft_options_unix_seconds_drops_source_even_when_iana() {
    let mut d = draft();
    d.interpretation = InterpretationChoice::UnixSeconds;
    d.format = TimestampOutputFormat::Iso;
    d.display_time_zone_kind = TimeZoneKindChoice::Utc;
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "Europe/London".to_owned();
    let options = draft_to_timestamp_options(&d);
    assert_eq!(options.source_time_zone, None);
    assert_eq!(
        options.to_json(),
        json!({
            "interpretation": { "kind": "unix", "unit": "seconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" },
        })
    );
}

#[test]
fn audit_draft_override_custom_carries_trimmed_options_json() {
    let mut d = draft();
    d.interpretation = InterpretationChoice::UnixMilliseconds;
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Europe/London".to_owned();
    assert_eq!(
        draft_to_column_override(&d).to_json(),
        json!({
            "mode": "custom",
            "rendererId": "datazen.timestamp",
            "options": {
                "interpretation": { "kind": "unix", "unit": "milliseconds" },
                "format": "iso-tz",
                "displayTimeZone": { "kind": "iana", "name": "Europe/London" },
            },
        })
    );
}


#[test]
fn audit_draft_validation_predicate_receives_the_trimmed_name() {
    let seen: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let mut d = draft();
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "  Europe/London  ".to_owned();
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "\tAsia/Shanghai\n".to_owned();
    let problems = validate_column_presentation_draft(&d, &|name: &str| {
        seen.borrow_mut().push(name.to_owned());
        known(name)
    });
    assert!(problems.is_empty());
    assert_eq!(seen.borrow().as_slice(), ["Europe/London", "Asia/Shanghai"]);
}

#[test]
fn audit_draft_validation_predicate_decides_knownness_not_a_hardcoded_list() {
    let mut d = draft();
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Mars/Olympus".to_owned();
    assert!(
        validate_column_presentation_draft(&d, &|_: &str| true).is_empty(),
        "a predicate that knows the name must pass it"
    );
    assert_eq!(
        validate_column_presentation_draft(&d, &|_: &str| false),
        vec![problem("displayTimeZone.name", "unknown time zone name")]
    );
}

#[test]
fn audit_draft_validation_predicate_not_called_when_not_needed() {
    let calls = Cell::new(0);
    let count = |_: &str| {
        calls.set(calls.get() + 1);
        true
    };
    let mut d = draft();
    d.mode = PresentationMode::Inherit;
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Europe/London".to_owned();
    assert!(validate_column_presentation_draft(&d, &count).is_empty());
    assert_eq!(calls.get(), 0);
    let mut d = draft();
    d.display_time_zone_kind = TimeZoneKindChoice::Utc;
    assert!(validate_column_presentation_draft(&d, &count).is_empty());
    assert_eq!(calls.get(), 0);
    let mut d = draft();
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Bad Name".to_owned();
    assert_eq!(
        validate_column_presentation_draft(&d, &count),
        vec![problem(
            "displayTimeZone.name",
            "expected a valid IANA time zone name"
        )]
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn audit_draft_validation_reports_both_unknown_zones_in_order() {
    let mut d = draft();
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Mars/Olympus".to_owned();
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "Venus/Aphrodite".to_owned();
    assert_eq!(
        validate_column_presentation_draft(&d, &known),
        vec![
            problem("displayTimeZone.name", "unknown time zone name"),
            problem("sourceTimeZone.name", "unknown time zone name"),
        ]
    );
}

#[test]
fn audit_draft_validation_source_zone_ignored_for_unix_even_when_unknown() {
    let calls = Cell::new(0);
    let mut d = draft();
    d.interpretation = InterpretationChoice::UnixSeconds;
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "Not A Zone".to_owned();
    assert!(validate_column_presentation_draft(&d, &|_: &str| {
        calls.set(calls.get() + 1);
        false
    })
    .is_empty());
    assert_eq!(calls.get(), 0);
}


#[test]
fn audit_draft_from_override_base_defaults_are_exact() {
    for kind in [
        PresentationSemanticKind::Instant,
        PresentationSemanticKind::LocalDatetime,
        PresentationSemanticKind::Date,
        PresentationSemanticKind::Time,
        PresentationSemanticKind::Text,
        PresentationSemanticKind::Other,
    ] {
        let draft = draft_from_column_override(&ColumnPresentationOverride::Inherit, None, kind);
        assert_eq!(
            draft,
            ColumnPresentationDraft {
                mode: PresentationMode::Inherit,
                interpretation: InterpretationChoice::Native,
                format: TimestampOutputFormat::IsoTz,
                display_time_zone_kind: TimeZoneKindChoice::Local,
                display_iana_name: "Asia/Shanghai".to_owned(),
                source_time_zone_kind: SourceTimeZoneChoice::None,
                source_iana_name: "Asia/Shanghai".to_owned(),
            },
            "kind {kind:?}"
        );
    }
    let draft = draft_from_column_override(
        &ColumnPresentationOverride::Raw,
        None,
        PresentationSemanticKind::Number,
    );
    assert_eq!(draft.mode, PresentationMode::Raw);
    assert_eq!(draft.interpretation, InterpretationChoice::UnixMilliseconds);
}

#[test]
fn audit_draft_from_override_global_options_drive_base() {
    let global = TimestampOptions {
        interpretation: TimestampInterpretation::Text,
        format: TimestampOutputFormat::Iso,
        display_time_zone: TimeZoneSpec::Local,
        source_time_zone: Some(TimeZoneSpec::Utc),
    };
    let draft = draft_from_column_override(
        &ColumnPresentationOverride::Inherit,
        Some(&global),
        PresentationSemanticKind::Text,
    );
    assert_eq!(draft.format, TimestampOutputFormat::Iso);
    assert_eq!(draft.display_time_zone_kind, TimeZoneKindChoice::Local);
    assert_eq!(draft.display_iana_name, "Asia/Shanghai");
    assert_eq!(draft.source_time_zone_kind, SourceTimeZoneChoice::None);
}

#[test]
fn audit_draft_from_override_ignores_renderer_id_like_typescript() {
    let current = ColumnPresentationOverride::Custom {
        renderer_id: "other.renderer".to_owned(),
        options: json!({
            "interpretation": { "kind": "text" },
            "format": "locale",
            "displayTimeZone": { "kind": "iana", "name": "Europe/London" },
            "sourceTimeZone": { "kind": "utc" },
        }),
    };
    let draft = draft_from_column_override(&current, None, PresentationSemanticKind::Text);
    assert_eq!(draft.mode, PresentationMode::Custom);
    assert_eq!(draft.interpretation, InterpretationChoice::Text);
    assert_eq!(draft.format, TimestampOutputFormat::Locale);
    assert_eq!(draft.display_time_zone_kind, TimeZoneKindChoice::Iana);
    assert_eq!(draft.display_iana_name, "Europe/London");
    assert_eq!(draft.source_time_zone_kind, SourceTimeZoneChoice::Utc);
}

#[test]
fn audit_draft_from_override_invalid_options_falls_back_to_base_plus_custom() {
    let global = TimestampOptions {
        interpretation: TimestampInterpretation::Native,
        format: TimestampOutputFormat::Locale,
        display_time_zone: TimeZoneSpec::Iana {
            name: "Europe/London".to_owned(),
        },
        source_time_zone: None,
    };
    let current = ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_owned(),
        options: json!({ "format": "rfc3339" }),
    };
    let draft =
        draft_from_column_override(&current, Some(&global), PresentationSemanticKind::Number);
    assert_eq!(
        draft,
        ColumnPresentationDraft {
            mode: PresentationMode::Custom,
            interpretation: InterpretationChoice::UnixMilliseconds,
            format: TimestampOutputFormat::Locale,
            display_time_zone_kind: TimeZoneKindChoice::Iana,
            display_iana_name: "Europe/London".to_owned(),
            source_time_zone_kind: SourceTimeZoneChoice::None,
            source_iana_name: "Asia/Shanghai".to_owned(),
        }
    );
}

#[test]
fn audit_draft_from_override_restores_iana_source_zone() {
    let current = ColumnPresentationOverride::Custom {
        renderer_id: "datazen.timestamp".to_owned(),
        options: json!({
            "interpretation": { "kind": "text" },
            "format": "iso-tz",
            "displayTimeZone": { "kind": "local" },
            "sourceTimeZone": { "kind": "iana", "name": "Europe/London" },
        }),
    };
    let draft = draft_from_column_override(&current, None, PresentationSemanticKind::Text);
    assert_eq!(draft.source_time_zone_kind, SourceTimeZoneChoice::Iana);
    assert_eq!(draft.source_iana_name, "Europe/London");
    assert!(validate_column_presentation_draft(&draft, &known).is_empty());
}


#[test]
fn audit_global_options_from_snapshot_variants() {
    assert_eq!(
        global_timestamp_options_from_snapshot(&ValuePresentationSnapshot::default()),
        None
    );
    assert_eq!(
        global_timestamp_options_from_snapshot(&snapshot_with(json!({ "format": "nope" }))),
        None
    );
    assert_eq!(
        global_timestamp_options_from_snapshot(&snapshot_with(valid_options_json())),
        Some(TimestampOptions {
            interpretation: TimestampInterpretation::Unix {
                unit: UnixUnit::Milliseconds
            },
            format: TimestampOutputFormat::IsoTz,
            display_time_zone: TimeZoneSpec::Local,
            source_time_zone: None,
        })
    );
    let mut snapshot = ValuePresentationSnapshot::default();
    snapshot.configs.insert(
        "other.renderer".to_owned(),
        VersionedPresentationConfig {
            config_version: 1,
            config: valid_options_json(),
        },
    );
    assert_eq!(global_timestamp_options_from_snapshot(&snapshot), None);
}


#[test]
fn audit_guards_reject_case_and_whitespace_variants() {
    for value in ["Native", "NATIVE", "native ", " native", "", "unix_seconds"] {
        assert!(!is_interpretation_choice(value), "{value:?}");
    }
    for value in ["ISO-TZ", "iso_tz", "iso-tz ", ""] {
        assert!(!is_output_format(value), "{value:?}");
    }
    for value in ["Local", "LOCAL", "local ", ""] {
        assert!(!is_time_zone_kind_choice(value), "{value:?}");
    }
    for value in ["None", "NONE", "none ", ""] {
        assert!(!is_source_time_zone_choice(value), "{value:?}");
    }
    assert!(is_interpretation_choice("unix-milliseconds"));
    assert!(is_output_format("locale"));
    assert!(is_time_zone_kind_choice("iana"));
    assert!(is_source_time_zone_choice("none"));
}

#[test]
fn audit_choice_from_str_round_trips_every_variant() {
    assert_eq!(
        InterpretationChoice::from_str("text"),
        Some(InterpretationChoice::Text)
    );
    assert_eq!(InterpretationChoice::from_str("bogus"), None);
    assert_eq!(
        TimeZoneKindChoice::from_str("utc"),
        Some(TimeZoneKindChoice::Utc)
    );
    assert_eq!(TimeZoneKindChoice::from_str("bogus"), None);
    assert_eq!(
        SourceTimeZoneChoice::from_str("iana"),
        Some(SourceTimeZoneChoice::Iana)
    );
    assert_eq!(SourceTimeZoneChoice::from_str("bogus"), None);
    assert_eq!(
        TimestampOutputFormat::from_str("iso"),
        Some(TimestampOutputFormat::Iso)
    );
    assert_eq!(TimestampOutputFormat::from_str("bogus"), None);
}


#[test]
fn audit_round_trip_text_with_iana_zones_is_stable() {
    let mut d = draft();
    d.interpretation = InterpretationChoice::Text;
    d.format = TimestampOutputFormat::Locale;
    d.display_time_zone_kind = TimeZoneKindChoice::Iana;
    d.display_iana_name = "Europe/London".to_owned();
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "Asia/Shanghai".to_owned();
    let override_ = draft_to_column_override(&d);
    let back = draft_from_column_override(&override_, None, PresentationSemanticKind::Text);
    assert_eq!(back, d);
    assert!(validate_column_presentation_draft(&back, &known).is_empty());
}

#[test]
fn audit_round_trip_unix_seconds_is_stable() {
    let mut d = draft();
    d.interpretation = InterpretationChoice::UnixSeconds;
    d.format = TimestampOutputFormat::Iso;
    d.display_time_zone_kind = TimeZoneKindChoice::Utc;
    d.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    d.source_iana_name = "Asia/Shanghai".to_owned();
    let override_ = draft_to_column_override(&d);
    let back = draft_from_column_override(&override_, None, PresentationSemanticKind::Number);
    assert_eq!(back.interpretation, InterpretationChoice::UnixSeconds);
    assert_eq!(back.format, TimestampOutputFormat::Iso);
    assert_eq!(back.display_time_zone_kind, TimeZoneKindChoice::Utc);
    assert_eq!(back.source_time_zone_kind, SourceTimeZoneChoice::None);
}
