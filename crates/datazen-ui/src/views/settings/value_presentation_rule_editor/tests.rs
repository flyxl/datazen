use super::*;
use crate::support::value_presentation::timestamp_contribution::timestamp_contribution;

fn sample_rule() -> ValuePresentationRule {
    let input = json!({
        "name": "epoch-ms",
        "enabled": true,
        "match": {
            "column": { "kind": "regex", "source": ".*_at$" }
        },
        "options": {
            "interpretation": { "kind": "unix", "unit": "milliseconds" },
            "format": "iso-tz",
            "displayTimeZone": { "kind": "local" }
        }
    });
    let ValuePresentationRuleValidation::Ok(rule) = validate_value_presentation_rule(&input) else {
        panic!("the fixture must validate");
    };
    *rule
}

#[test]
fn the_default_form_matches_react() {
    let form = RuleFormState::default_form();
    assert_eq!(form.name.text, "");
    assert!(form.enabled);
    assert_eq!(form.table_mode, PatternMode::Exact);
    assert_eq!(
        form.column_mode,
        PatternMode::Regex,
        "the column defaults to regex"
    );
    assert_eq!(form.type_mode, PatternMode::Exact);
    assert!(!form.table_ignore_case && !form.column_ignore_case && !form.type_ignore_case);
    assert_eq!(form.interpretation, InterpretationChoice::UnixMilliseconds);
    assert_eq!(form.format, FormatSerde::IsoTz);
    assert_eq!(form.display_time_zone_kind, TimeZoneKindChoice::Local);
    assert_eq!(form.source_time_zone_kind, SourceTimeZoneChoice::None);
    assert_eq!(form.display_iana_name.text, "");
    // The wire vocabulary round-trips.
    assert_eq!(PatternMode::from_wire("exact"), Some(PatternMode::Exact));
    assert_eq!(PatternMode::from_wire("regex"), Some(PatternMode::Regex));
    assert_eq!(PatternMode::from_wire("fuzzy"), None);
    assert_eq!(
        InterpretationChoice::from_wire("unix-seconds"),
        Some(InterpretationChoice::UnixSeconds)
    );
    assert_eq!(InterpretationChoice::from_wire("unix"), None);
    assert_eq!(format_from_wire("iso-tz"), Some(FormatSerde::IsoTz));
    assert_eq!(format_from_wire("rfc"), None);
    assert_eq!(
        SourceTimeZoneChoice::from_wire("none"),
        Some(SourceTimeZoneChoice::None)
    );
    assert_eq!(
        TimeZoneKindChoice::from_wire("iana"),
        Some(TimeZoneKindChoice::Iana)
    );
}

#[test]
fn pattern_input_trims_and_flags() {
    assert_eq!(
        pattern_input(PatternMode::Exact, "  orders  ", false),
        Some(json!({"kind": "exact", "value": "orders"}))
    );
    assert_eq!(
        pattern_input(PatternMode::Regex, "  .*_at$  ", false),
        Some(json!({"kind": "regex", "source": ".*_at$"}))
    );
    assert_eq!(
        pattern_input(PatternMode::Regex, ".*_AT$", true),
        Some(json!({"kind": "regex", "source": ".*_AT$", "flags": "i"}))
    );
    // Only 'i' exists — never the other flags.
    assert_eq!(pattern_input(PatternMode::Exact, "   ", false), None);
    assert_eq!(pattern_input(PatternMode::Regex, "", true), None);
    // The time zone spec trims the IANA name.
    assert_eq!(
        time_zone_spec(TimeZoneKindChoice::Iana, "  Asia/Shanghai "),
        TimeZoneSpec::Iana {
            name: "Asia/Shanghai".to_owned()
        }
    );
    assert_eq!(
        time_zone_spec(TimeZoneKindChoice::Utc, "ignored"),
        TimeZoneSpec::Utc
    );
}

#[test]
fn the_form_assembles_the_rule_input() {
    let mut form = RuleFormState::default_form();
    form.name.text = "epoch-ms".to_owned();
    form.column_value.text = ".*_at$".to_owned();
    form.connection_id.text = "  pg-main ".to_owned();
    form.table_value.text = "   ".to_owned(); // blank → absent
    let input = form_to_rule_input(&form);
    // The blank trims vanish; the connection trims.
    assert_eq!(input["match"]["connectionId"], json!("pg-main"));
    assert!(input["match"].get("table").is_none());
    assert_eq!(
        input["match"]["column"],
        json!({"kind": "regex", "source": ".*_at$"})
    );
    assert_eq!(
        input["options"]["interpretation"],
        json!({"kind": "unix", "unit": "milliseconds"})
    );
    assert_eq!(input["options"]["format"], json!("iso-tz"));
    assert_eq!(
        input["options"]["displayTimeZone"],
        json!({"kind": "local"})
    );
    assert!(input["options"].get("sourceTimeZone").is_none());
    // The source zone appears only when chosen.
    form.interpretation = InterpretationChoice::Native;
    form.source_time_zone_kind = SourceTimeZoneChoice::Iana;
    form.source_iana_name.text = "UTC".to_owned();
    let input = form_to_rule_input(&form);
    assert_eq!(
        input["options"]["sourceTimeZone"],
        json!({"kind": "iana", "name": "UTC"})
    );
    assert_eq!(
        input["options"]["interpretation"],
        json!({"kind": "native"})
    );
}

#[test]
fn the_form_round_trips_a_rule() {
    let rule = sample_rule();
    let form = form_from_rule(&rule);
    assert_eq!(form.name.text, "epoch-ms");
    assert!(form.enabled);
    assert_eq!(form.column_mode, PatternMode::Regex);
    assert_eq!(form.column_value.text, ".*_at$");
    assert!(!form.column_ignore_case);
    // An absent pattern keeps the field's default mode + blank.
    assert_eq!(form.table_mode, PatternMode::Exact);
    assert_eq!(form.table_value.text, "");
    // An absent pattern keeps the field's default mode + blank
    // (the column's own default is regex).
    let table_only = json!({
        "name": "table-only",
        "enabled": true,
        "match": { "table": { "kind": "exact", "value": "orders" } },
        "options": {
            "interpretation": { "kind": "unix", "unit": "seconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" }
        }
    });
    let ValuePresentationRuleValidation::Ok(table_only) =
        validate_value_presentation_rule(&table_only)
    else {
        panic!("the fixture must validate");
    };
    let form = form_from_rule(&table_only);
    assert_eq!(form.table_mode, PatternMode::Exact);
    assert_eq!(form.table_value.text, "orders");
    assert_eq!(
        form.column_mode,
        PatternMode::Regex,
        "the absent column keeps the regex default"
    );
    assert_eq!(form.column_value.text, "");
    // A unix-seconds rule round-trips its unit (the split
    // survives the form).
    let input = form_to_rule_input(&form);
    let ValuePresentationRuleValidation::Ok(round) = validate_value_presentation_rule(&input)
    else {
        panic!("the seconds round trip must validate");
    };
    assert_eq!(round.options, table_only.options);
    // A flags 'i' regex latches the ignore-case checkbox.
    let flagged = json!({
        "name": "flagged",
        "enabled": false,
        "match": { "column": { "kind": "regex", "source": "X", "flags": "i" } },
        "options": {
            "interpretation": { "kind": "native" },
            "format": "locale",
            "displayTimeZone": { "kind": "iana", "name": "Asia/Shanghai" },
            "sourceTimeZone": { "kind": "utc" }
        }
    });
    let ValuePresentationRuleValidation::Ok(flagged) = validate_value_presentation_rule(&flagged)
    else {
        panic!("the fixture must validate");
    };
    let form = form_from_rule(&flagged);
    assert!(!form.enabled);
    assert!(form.column_ignore_case);
    assert_eq!(form.interpretation, InterpretationChoice::Native);
    assert_eq!(form.format, FormatSerde::Locale);
    assert_eq!(form.display_time_zone_kind, TimeZoneKindChoice::Iana);
    assert_eq!(form.display_iana_name.text, "Asia/Shanghai");
    assert_eq!(form.source_time_zone_kind, SourceTimeZoneChoice::Utc);
}

#[test]
fn every_edit_clears_the_error() {
    let mut state = ValuePresentationRuleEditorState::new(Some(&sample_rule()));
    state.error = Some("stale".to_owned());
    state.edit_landed();
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_enabled(false);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_column_mode(PatternMode::Exact);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_interpretation(InterpretationChoice::Native);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_format(FormatSerde::Locale);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_display_time_zone_kind(TimeZoneKindChoice::Iana);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_source_time_zone_kind(SourceTimeZoneChoice::Utc);
    assert_eq!(state.error, None);
    state.error = Some("stale".to_owned());
    state.set_table_ignore_case(true);
    assert_eq!(state.error, None);
    // The source-time-zone face follows the interpretation.
    assert!(state.show_source_time_zone());
    state.set_interpretation(InterpretationChoice::UnixMilliseconds);
    assert!(!state.show_source_time_zone());
}

#[test]
fn an_invalid_rule_refuses_with_the_pathed_sentence() {
    let mut state = ValuePresentationRuleEditorState::new(None);
    // No name and no match conditions: two problems.
    assert!(state.begin_save(&[]).is_none());
    let error = state.error.expect("the refusal sentence");
    assert!(error.starts_with(t("settings.valuePresentation.rules.editor.invalidRule")));
    assert!(error.contains("name"));
    // A duplicate name refuses alone.
    let mut state = ValuePresentationRuleEditorState::new(None);
    state.form.name.text = "epoch-ms".to_owned();
    state.form.column_value.text = ".*_at$".to_owned();
    let others = vec!["epoch-ms".to_owned()];
    assert!(state.begin_save(&others).is_none());
    assert_eq!(
        state.error.as_deref(),
        Some(t("settings.valuePresentation.rules.editor.duplicateName"))
    );
    // A fresh valid name saves the validated rule.
    state.form.name.text = "epoch-ms-2".to_owned();
    let saved = state.begin_save(&others).expect("the validated rule");
    assert_eq!(saved.name, "epoch-ms-2");
    assert!(saved.r#match.column.is_some());
}

#[test]
fn the_sample_preview_walks_its_five_faces() {
    let environment = PresentationEnvironment {
        locale: "en-US",
        local_time_zone: "Asia/Shanghai",
    };
    // A blank sample is no-sample (configuring stays allowed).
    let mut state = ValuePresentationRuleEditorState::new(Some(&sample_rule()));
    assert_eq!(
        state.sample_preview(None, environment),
        RuleSamplePreview::NoSample
    );
    // An invalid form never previews either.
    state.form.name.text = "has space".to_owned();
    state.form.sample_value.text = "1700000000000".to_owned();
    state.form.sample_column.text = "created_at".to_owned();
    assert_eq!(
        state.sample_preview(None, environment),
        RuleSamplePreview::NoSample
    );
    state.form.name.text = "epoch-ms".to_owned();
    // A valid form without a contribution is unavailable.
    assert_eq!(
        state.sample_preview(None, environment),
        RuleSamplePreview::Unavailable
    );
    // A value without a column is still no-sample (both are
    // required before anything runs).
    state.form.sample_column.text = String::new();
    state.form.sample_value.text = "1700000000000".to_owned();
    assert_eq!(
        state.sample_preview(None, environment),
        RuleSamplePreview::NoSample
    );
    state.form.sample_column.text = "created_at".to_owned();
    assert_eq!(
        state.sample_preview(None, environment),
        RuleSamplePreview::Unavailable
    );
    // The bundled contribution: a matching, applicable column
    // presents (the int8 sample type resolves to Number, and
    // unix applies to numbers).
    state.form.sample_type.text = "int8".to_owned();
    let contribution = timestamp_contribution();
    match state.sample_preview(Some(contribution.clone()), environment) {
        RuleSamplePreview::Matched { text, .. } => {
            assert!(!text.is_empty(), "the unix-millis sample formats");
        }
        other => panic!("a matching sample presents: {other:?}"),
    }
    // A typeless sample column is semantic-other: the honest
    // not-applicable unchanged (React's own gate).
    state.form.sample_type.text = String::new();
    match state.sample_preview(Some(contribution.clone()), environment) {
        RuleSamplePreview::MatchedUnchanged { reason } => {
            assert_eq!(reason.as_deref(), Some("not-applicable"));
        }
        other => panic!("a typeless sample stays unchanged: {other:?}"),
    }
    // A non-matching column is not-matched.
    state.form.sample_type.text = "int8".to_owned();
    state.form.sample_column.text = "total_price".to_owned();
    assert_eq!(
        state.sample_preview(Some(contribution), environment),
        RuleSamplePreview::NotMatched
    );
    // A non-integer unix sample falls back unchanged.
    state.form.sample_column.text = "created_at".to_owned();
    state.form.sample_value.text = "not-a-number".to_owned();
    match state.sample_preview(Some(timestamp_contribution()), environment) {
        RuleSamplePreview::MatchedUnchanged { .. } => {}
        other => panic!("an unparsable unix sample stays unchanged: {other:?}"),
    }
}

#[test]
fn the_source_context_needs_table_and_connection_both() {
    let environment = PresentationEnvironment {
        locale: "en-US",
        local_time_zone: "Asia/Shanghai",
    };
    let rule = sample_rule();
    let contribution = timestamp_contribution();
    // Both present: the source rides.
    let preview = compute_rule_sample_preview(&RuleSampleInput {
        rule: &rule,
        sample_value: "1700000000000",
        sample_column: "created_at",
        sample_type_name: Some("int8"),
        sample_connection_id: Some("pg-main"),
        sample_database: Some("shop"),
        sample_namespace: None,
        sample_table: Some("orders"),
        contribution: Some(contribution.clone()),
        environment,
    });
    assert!(matches!(preview, RuleSamplePreview::Matched { .. }));
    // The table without the connection: no source (React's own
    // condition), still presented.
    let preview = compute_rule_sample_preview(&RuleSampleInput {
        rule: &rule,
        sample_value: "1700000000000",
        sample_column: "created_at",
        sample_type_name: Some("int8"),
        sample_connection_id: None,
        sample_database: None,
        sample_namespace: None,
        sample_table: Some("orders"),
        contribution: Some(contribution),
        environment,
    });
    assert!(matches!(preview, RuleSamplePreview::Matched { .. }));
}

#[test]
fn the_select_machine_toggles_and_closes() {
    let mut state = ValuePresentationRuleEditorState::new(None);
    assert_eq!(state.open_select, None);
    state.toggle_select(EditorSelect::Interpretation);
    assert_eq!(state.open_select, Some(EditorSelect::Interpretation));
    // The same select toggles closed; a different one switches.
    state.toggle_select(EditorSelect::Interpretation);
    assert_eq!(state.open_select, None);
    state.toggle_select(EditorSelect::Format);
    state.toggle_select(EditorSelect::DisplayTimeZone);
    assert_eq!(state.open_select, Some(EditorSelect::DisplayTimeZone));
    // The scrim's close clears whatever is open.
    state.close_select();
    assert_eq!(state.open_select, None);
}

#[test]
fn a_new_rule_and_an_edit_ride_the_same_form() {
    let fresh = ValuePresentationRuleEditorState::new(None);
    assert!(fresh.is_new());
    assert_eq!(fresh.form.name.text, "");
    let editing = ValuePresentationRuleEditorState::new(Some(&sample_rule()));
    assert!(!editing.is_new());
    assert_eq!(editing.form.name.text, "epoch-ms");
    assert_eq!(
        editing.initial_rule.as_ref().map(|r| r.name.as_str()),
        Some("epoch-ms")
    );
    // The rule the form assembles is structurally the rule that
    // loaded it (the canonical round trip).
    let input = form_to_rule_input(&editing.form);
    let ValuePresentationRuleValidation::Ok(round) = validate_value_presentation_rule(&input)
    else {
        panic!("the round trip must validate");
    };
    assert_eq!(round.name, sample_rule().name);
    assert_eq!(round.options, sample_rule().options);
}
