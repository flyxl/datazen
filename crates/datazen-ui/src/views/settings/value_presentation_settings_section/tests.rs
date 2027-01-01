use super::*;
use crate::support::value_presentation::contracts::SemanticKind;
use crate::support::value_presentation::settings::parse_stored_value_presentation_settings;
use crate::support::value_presentation::timestamp_contribution::timestamp_contribution;
use crate::views::settings::value_presentation_section_helpers::{
    format_preview_sample, preview_sample_for, DEFAULT_TIMESTAMP_OPTIONS,
};
use serde_json::json;

fn stored_with_renderer(
    enabled: bool,
    options: serde_json::Value,
) -> StoredValuePresentationSettings {
    parse_stored_value_presentation_settings(&json!({
        "version": 1,
        "renderers": {
            "datazen.timestamp": { "enabled": enabled, "options": options }
        }
    }))
}

fn valid_options() -> serde_json::Value {
    json!({
        "interpretation": { "kind": "native" },
        "format": "iso-tz",
        "displayTimeZone": { "kind": "local" }
    })
}

fn sample_rule(name: &str) -> ValuePresentationRule {
    let input = json!({
        "name": name,
        "enabled": true,
        "match": { "column": { "kind": "exact", "value": "created_at" } },
        "options": {
            "interpretation": { "kind": "unix", "unit": "milliseconds" },
            "format": "iso",
            "displayTimeZone": { "kind": "utc" }
        }
    });
    let ValuePresentationRuleValidation::Ok(rule) = validate_value_presentation_rule(&input) else {
        panic!("the fixture must validate");
    };
    *rule
}

#[test]
fn the_draft_reads_the_store() {
    // No entry → the default-off face.
    let empty = parse_stored_value_presentation_settings(&json!({"version": 1}));
    let draft = draft_from_stored(&empty);
    assert!(!draft.enabled);
    assert_eq!(draft.options, DEFAULT_TIMESTAMP_OPTIONS);
    // A valid entry rides through.
    let stored = stored_with_renderer(true, valid_options());
    let draft = draft_from_stored(&stored);
    assert!(draft.enabled);
    assert_eq!(draft.options.format, FormatSerde::IsoTz);
    // An illegal options value keeps the switch, falls the
    // options back.
    let stored = stored_with_renderer(true, json!({ "format": "nope" }));
    let draft = draft_from_stored(&stored);
    assert!(draft.enabled);
    assert_eq!(draft.options, DEFAULT_TIMESTAMP_OPTIONS);
}

#[test]
fn the_preview_samples_and_options() {
    // The PRD §4 double anchors.
    let native = preview_sample_for(InterpretationChoice::Native);
    assert_eq!(native.value, json!("2026-01-15T14:30:00Z"));
    assert_eq!(native.semantic_kind, SemanticKind::Instant);
    let millis = preview_sample_for(InterpretationChoice::UnixMilliseconds);
    assert_eq!(millis.value, json!(1705316400000u64));
    assert_eq!(millis.semantic_kind, SemanticKind::Number);
    let text = preview_sample_for(InterpretationChoice::Text);
    assert_eq!(text.semantic_kind, SemanticKind::LocalDatetime);
    // buildPreviewOptions: unix drops the source zone; text
    // defaults it to UTC; native keeps the draft's.
    let mut draft_options = DEFAULT_TIMESTAMP_OPTIONS;
    draft_options.source_time_zone = Some(TimeZoneSpec::Iana {
        name: "Asia/Shanghai".to_owned(),
    });
    let unix = build_preview_options(&draft_options, InterpretationChoice::UnixSeconds);
    assert_eq!(unix.source_time_zone, None, "unix carries no source zone");
    assert!(matches!(
        unix.interpretation,
        crate::support::value_presentation::timestamp_config::TimestampInterpretation::Unix {
            unit: crate::support::value_presentation::timestamp_config::UnixUnitSerde::Seconds
        }
    ));
    let text = build_preview_options(&draft_options, InterpretationChoice::Text);
    assert_eq!(
        text.source_time_zone,
        Some(TimeZoneSpec::Iana {
            name: "Asia/Shanghai".to_owned()
        })
    );
    let bare = build_preview_options(&DEFAULT_TIMESTAMP_OPTIONS, InterpretationChoice::Text);
    assert_eq!(
        bare.source_time_zone,
        Some(TimeZoneSpec::Utc),
        "text defaults to UTC"
    );
    let native = build_preview_options(&draft_options, InterpretationChoice::Native);
    assert_eq!(native.source_time_zone, draft_options.source_time_zone);
    // format_preview_sample.
    assert_eq!(format_preview_sample(&json!("abc")), "abc");
    assert_eq!(format_preview_sample(&json!(1705316400u64)), "1705316400");
    assert_eq!(format_preview_sample(&json!(null)), "");
}

#[test]
fn the_preview_walks_its_faces() {
    let environment = PresentationEnvironment {
        locale: "en-US",
        local_time_zone: "Asia/Shanghai",
    };
    // No contribution → unavailable.
    assert!(matches!(
        compute_timestamp_preview(
            None,
            &DEFAULT_TIMESTAMP_OPTIONS,
            InterpretationChoice::Native,
            environment
        ),
        TimestampPreviewResult::Unavailable { .. }
    ));
    // A bad IANA zone in the options: the config validates
    // structurally, and present's honest fallback carries the
    // reason (the same road as the runtime — the typed options
    // cannot be structurally invalid here).
    let mut bad = DEFAULT_TIMESTAMP_OPTIONS;
    bad.display_time_zone = TimeZoneSpec::Iana {
        name: "Nope/Nope".to_owned(),
    };
    match compute_timestamp_preview(
        Some(&timestamp_contribution()),
        &bad,
        InterpretationChoice::Native,
        environment,
    ) {
        TimestampPreviewResult::Unchanged { reason, .. } => {
            assert_eq!(reason.as_deref(), Some("invalid-time-zone"));
        }
        other => panic!("a bad zone falls back unchanged: {other:?}"),
    }
    // A good native preview presents.
    match compute_timestamp_preview(
        Some(&timestamp_contribution()),
        &DEFAULT_TIMESTAMP_OPTIONS,
        InterpretationChoice::Native,
        environment,
    ) {
        TimestampPreviewResult::Text { text, .. } => {
            assert!(!text.is_empty(), "the native sample formats");
        }
        other => panic!("a good preview presents: {other:?}"),
    }
}

#[test]
fn the_panel_edits_and_dirties() {
    let stored = stored_with_renderer(false, valid_options());
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    assert!(!state.is_dirty());
    state.note_save_ok();
    assert!(state.saved);
    // Every edit clears the saved marker.
    state.set_enabled(true);
    assert!(!state.saved);
    assert!(state.is_dirty());
    state.note_save_ok();
    state.set_format(FormatSerde::Locale);
    assert!(!state.saved);
    state.note_save_ok();
    state.set_time_zone_kind(TimeZoneKindChoice::Iana);
    assert!(!state.saved);
    assert!(state.is_dirty());
    // The IANA name rides live and trimmed into optionsToSave.
    state.iana_name.text = "  Asia/Shanghai  ".to_owned();
    assert_eq!(
        state.options_to_save().display_time_zone,
        TimeZoneSpec::Iana {
            name: "Asia/Shanghai".to_owned()
        }
    );
    // The format-invalid / unknown gates.
    assert!(!state.iana_format_invalid(), "Asia/Shanghai is known");
    assert!(!state.iana_unknown());
    // A bad charset is the format error; a well-formed but
    // unknown zone is the zone error.
    state.iana_name.text = "Not A Zone".to_owned();
    assert!(state.iana_format_invalid());
    assert!(!state.iana_unknown());
    state.iana_name.text = "Nope/Nope".to_owned();
    assert!(!state.iana_format_invalid());
    assert!(
        state.iana_unknown(),
        "the charset passes, the zone is unknown"
    );
    // The saved marker's face needs !isDirty.
    assert!(!state.shows_saved());
}

#[test]
fn the_save_gates_and_plan() {
    let stored = parse_stored_value_presentation_settings(&json!({"version": 1}));
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    // An invalid IANA name refuses before anything runs.
    state.set_time_zone_kind(TimeZoneKindChoice::Iana);
    state.iana_name.text = "Not A Zone".to_owned();
    assert!(state.begin_save(None).is_none());
    assert_eq!(
        state.error.as_deref(),
        Some(t("settings.valuePresentation.ianaInvalid"))
    );
    assert!(!state.saving);
    // A well-formed but unknown zone refuses with its own
    // sentence.
    state.iana_name.text = "Nope/Nope".to_owned();
    assert!(state.begin_save(None).is_none());
    assert_eq!(
        state.error.as_deref(),
        Some(t("settings.valuePresentation.ianaUnknown"))
    );
    assert!(!state.saving);
    // A valid form plans the write.
    state.set_time_zone_kind(TimeZoneKindChoice::Local);
    state.set_enabled(true);
    state.set_format(FormatSerde::IsoTz);
    let expected_options = serde_json::to_value(state.options_to_save()).unwrap();
    let update = state.begin_save(None).expect("the actual command");
    assert!(state.saving);
    assert_eq!(state.error, None);
    assert_eq!(
        update.timestamp_renderer,
        Some(NativeTimestampRendererUpdate {
            enabled: true,
            options: expected_options
        })
    );
    assert_eq!(update.rules, None, "the rules path did not write");
    assert_eq!(update.column_override, None);
    // The answers settle.
    state.note_save_ok();
    assert!(state.saved);
    assert!(!state.saving);
    state.note_save_error();
    assert!(!state.saved);
    assert_eq!(
        state.error.as_deref(),
        Some(t("settings.valuePresentation.saveFailed"))
    );
    assert!(!state.saving);
}

#[test]
fn the_rules_plan_writes_the_list() {
    let stored = parse_stored_value_presentation_settings(&json!({"version": 1}));
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    state.set_editing_rule(Some(EditingRule::New));
    state.save_rule_draft(sample_rule("epoch-ms"));
    let update = state.begin_save(None).expect("the actual command");
    assert_eq!(
        update.timestamp_renderer, None,
        "the untouched format did not write"
    );
    assert_eq!(
        update.rules,
        Some(vec![serde_json::to_value(sample_rule("epoch-ms")).unwrap()])
    );
    assert_eq!(update.column_override, None);
}

#[test]
fn clean_and_two_dirty_paths_emit_only_the_actual_owned_command_fields() {
    let stored = parse_stored_value_presentation_settings(&json!({"version":1}));
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    let clean = state.begin_save(None).expect("a defensive no-op command");
    assert_eq!(clean.timestamp_renderer, None);
    assert_eq!(clean.rules, None);
    assert_eq!(clean.column_override, None);
    state.note_save_ok();
    state.set_enabled(true);
    state.set_editing_rule(Some(EditingRule::New));
    state.save_rule_draft(sample_rule("epoch-ms"));
    let expected_options = serde_json::to_value(state.options_to_save()).unwrap();
    let update = state.begin_save(None).unwrap();
    assert_eq!(
        update.timestamp_renderer,
        Some(NativeTimestampRendererUpdate {
            enabled: true,
            options: expected_options,
        })
    );
    assert_eq!(
        update.rules,
        Some(vec![serde_json::to_value(sample_rule("epoch-ms")).unwrap()])
    );
    assert_eq!(update.column_override, None);
}

#[test]
fn invalid_defensive_rule_never_yields_a_command_even_if_format_is_dirty() {
    let stored = parse_stored_value_presentation_settings(&json!({"version":1}));
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    state.set_enabled(true);
    let mut invalid = sample_rule("invalid");
    invalid.name.clear();
    state.rule_drafts.push(invalid);
    assert!(state.begin_save(None).is_none());
    assert!(!state.saving);
    assert!(state.error.is_some());
    assert_eq!(state.rule_drafts.len(), 1);
}

#[test]
fn the_rule_list_edits() {
    let mut stored = parse_stored_value_presentation_settings(&json!({"version": 1}));
    stored.rules = Some(vec![sample_rule("a"), sample_rule("b"), sample_rule("c")]);
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    assert_eq!(state.rule_drafts.len(), 3);
    // A stale row can disappear while its former neighbour still exists.
    state.move_rule(3, -1);
    state.move_rule(usize::MAX, 1);
    state.move_rule(0, -1);
    assert_eq!(
        state
            .rule_drafts
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    state.move_rule(0, 1);
    assert_eq!(
        state
            .rule_drafts
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["b", "a", "c"]
    );
    state.move_rule(2, 1);
    assert_eq!(
        state
            .rule_drafts
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["b", "a", "c"],
        "the last row cannot move down"
    );
    // The toggle flips in place (and does NOT clear the saved
    // marker — React's own verbatim).
    state.note_save_ok();
    state.toggle_rule_enabled(1);
    assert!(!state.rule_drafts[1].enabled);
    assert!(state.saved, "the toggle keeps the saved marker (verbatim)");
    // The delete removes (same verbatim rule).
    state.delete_rule(0);
    assert_eq!(
        state
            .rule_drafts
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "c"]
    );
    assert!(state.saved);
    // The editor arms per edit.
    state.set_editing_rule(Some(EditingRule::Index(0)));
    assert_eq!(state.editor.form.name.text, "a");
    assert_eq!(
        state.editing_other_names(),
        vec!["c".to_owned()],
        "the other row"
    );
    state.save_rule_draft(sample_rule("renamed"));
    assert_eq!(state.rule_drafts[0].name, "renamed");
    assert!(!state.saved, "a rule save clears the marker");
    assert_eq!(state.editing_rule, None);
    // A new edit arms the blank editor and lists the others.
    state.set_editing_rule(Some(EditingRule::New));
    assert_eq!(state.editor.form.name.text, "");
    assert_eq!(
        state.editing_other_names(),
        vec!["renamed".to_owned(), "c".to_owned()]
    );
    // The add gate.
    assert!(!state.rules_add_gate(), "an edit in flight blocks the add");
    state.set_editing_rule(None);
    assert!(state.rules_add_gate());
    // The cap: at MAX rules the add refuses.
    for index in 0..MAX_VALUE_PRESENTATION_RULES {
        state.rule_drafts.push(sample_rule(&format!("r{index}")));
    }
    assert!(!state.rules_add_gate(), "the cap refuses the add");
}

#[test]
fn the_t11_external_update_ruling() {
    let stored = parse_stored_value_presentation_settings(&json!({"version": 1}));
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    // A local edit, then another window saves.
    state.set_format(FormatSerde::Locale);
    let mut other = stored.clone();
    other.renderers.insert(
        "datazen.timestamp".to_owned(),
        crate::support::value_presentation::settings::StoredRendererSettings {
            enabled: true,
            options: valid_options(),
        },
    );
    state.note_stored(Rc::new(other.clone()));
    assert!(state.external_update, "the pending edit only prompts");
    assert_eq!(
        state.draft.options.format,
        FormatSerde::Locale,
        "the draft survives"
    );
    // The reload button overwrites.
    state.reset_to_stored();
    assert!(!state.external_update);
    assert_eq!(
        state.draft.options.format,
        FormatSerde::IsoTz,
        "the saved value lands"
    );
    assert!(state.draft.enabled);
    // A change the draft already echoes (our own save's echo)
    // rebuilds without prompting.
    state.set_enabled(false);
    let mut echoed = other.clone();
    echoed.renderers.insert(
        "datazen.timestamp".to_owned(),
        crate::support::value_presentation::settings::StoredRendererSettings {
            enabled: false,
            options: valid_options(),
        },
    );
    state.note_stored(Rc::new(echoed.clone()));
    assert!(!state.external_update);
    assert!(!state.draft.enabled);
    // A pure external change (no local edits) also rebuilds.
    let mut pure = echoed.clone();
    pure.renderers.insert(
        "datazen.timestamp".to_owned(),
        crate::support::value_presentation::settings::StoredRendererSettings {
            enabled: true,
            options: valid_options(),
        },
    );
    state.note_stored(Rc::new(pure.clone()));
    assert!(!state.external_update);
    assert!(state.draft.enabled);
    assert!(!state.is_dirty());
}

#[test]
fn late_rule_actions_cannot_change_a_replacement_row_or_an_open_edit() {
    let mut stored = parse_stored_value_presentation_settings(&json!({"version": 1}));
    let old = sample_rule("old");
    let current = sample_rule("current");
    stored.rules = Some(vec![old.clone(), current.clone()]);
    let mut state = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    assert_eq!(state.rule_destination(0, -1), None);
    assert_eq!(state.rule_destination(0, 1), Some(1));
    assert_eq!(state.rule_destination(2, -1), None);
    state.delete_rule(0);
    state.apply_rule_action(0, &old, ValuePresentationSettingsSectionState::delete_rule);
    state.apply_rule_action(
        1,
        &current,
        ValuePresentationSettingsSectionState::toggle_rule_enabled,
    );
    assert_eq!(state.rule_drafts, std::slice::from_ref(&current));
    state.set_editing_rule(Some(EditingRule::Index(0)));
    state.apply_rule_action(
        0,
        &current,
        ValuePresentationSettingsSectionState::delete_rule,
    );
    assert_eq!(state.rule_drafts, std::slice::from_ref(&current));
    state.set_editing_rule(None);
    state.apply_rule_action(
        0,
        &current,
        ValuePresentationSettingsSectionState::toggle_rule_enabled,
    );
    state.apply_rule_action(
        0,
        &current,
        ValuePresentationSettingsSectionState::toggle_rule_enabled,
    );
    assert_ne!(state.rule_drafts[0].enabled, current.enabled);
    state.note_save_ok();
    let rows = state.rule_drafts.clone();
    state.move_rule(rows.len(), -1);
    state.move_rule(usize::MAX, 1);
    assert_eq!(state.rule_drafts, rows);
    assert!(state.saved);
}

#[test]
fn typed_snapshot_matches_the_previous_serialized_change_oracle() {
    use crate::support::value_presentation::contracts::ColumnPresentationOverride;
    use crate::support::value_presentation::settings::StoredRendererSettings;
    use crate::views::settings::value_presentation_section_helpers::same_stored_snapshot;

    let mut base = stored_with_renderer(true, valid_options());
    base.renderers.insert(
        "unknown.renderer".into(),
        StoredRendererSettings {
            enabled: true,
            options: serde_json::from_str(r#"{"array":[-0.0,1,1.0,null],"ordered":{"b":2,"a":1}}"#)
                .unwrap(),
        },
    );
    base.extra
        .insert("opaque".into(), json!({"nested":[{"negative":-0.0}]}));
    base.column_overrides = Some(
        [
            ("one".into(), ColumnPresentationOverride::Raw),
            (
                "two".into(),
                ColumnPresentationOverride::Custom {
                    renderer_id: "future.renderer".into(),
                    options: json!({"nested":[-0.0, ["x"]]}),
                },
            ),
        ]
        .into(),
    );
    base.rules = Some(vec![sample_rule("epoch-ms")]);

    let mut variants = vec![base.clone(), base.clone()];
    let mut changed = base.clone();
    changed
        .renderers
        .get_mut("unknown.renderer")
        .unwrap()
        .options["array"][0] = json!(0.0);
    variants.push(changed);
    let mut changed = base.clone();
    changed
        .renderers
        .get_mut("unknown.renderer")
        .unwrap()
        .options["ordered"] = serde_json::from_str(r#"{"a":1,"b":2}"#).unwrap();
    variants.push(changed);
    let mut changed = base.clone();
    changed.extra.get_mut("opaque").unwrap()["nested"][0]["negative"] = json!(0.0);
    variants.push(changed);
    let mut changed = base.clone();
    if let ColumnPresentationOverride::Custom { options, .. } = changed
        .column_overrides
        .as_mut()
        .unwrap()
        .get_mut("two")
        .unwrap()
    {
        options["nested"][0] = json!(0.0);
    }
    variants.push(changed);
    let mut changed = base.clone();
    changed.rules.as_mut().unwrap()[0].enabled = false;
    variants.push(changed);
    let mut changed = base.clone();
    changed.column_overrides.as_mut().unwrap().remove("one");
    variants.push(changed);
    let mut changed = base.clone();
    changed.column_overrides = None;
    variants.push(changed);
    let mut changed = base.clone();
    changed.version = 99;
    variants.push(changed);

    for a in &variants {
        for b in &variants {
            assert_eq!(
                same_stored_snapshot(a, b),
                serde_json::to_string(a).unwrap() == serde_json::to_string(b).unwrap(),
                "same typed snapshot must retain the exact prior serialized comparison"
            );
        }
    }
    assert!(
        !same_stored_snapshot(&base, &variants[2]),
        "signed zero in opaque options changes the receipt"
    );
}

#[test]
fn equal_receipts_share_storage_and_dirty_external_changes_keep_the_applied_snapshot() {
    let mut old = stored_with_renderer(false, valid_options());
    old.extra.insert(
        "untouched".into(),
        json!({"zero":-0.0,"large":"x".repeat(256 * 1024)}),
    );
    let old = Rc::new(old);
    let mut state = ValuePresentationSettingsSectionState::new(Rc::clone(&old));
    assert!(Rc::ptr_eq(&state.stored, &old));
    assert!(Rc::ptr_eq(&state.applied_stored.0, &old));
    state.set_format(FormatSerde::Locale);
    state.note_stored(Rc::clone(&old));
    assert!(!state.external_update, "same receipt does not prompt");

    let same = Rc::new(old.as_ref().clone());
    state.note_stored(Rc::clone(&same));
    assert!(Rc::ptr_eq(&state.stored, &same));
    assert!(Rc::ptr_eq(&state.applied_stored.0, &same));
    assert!(state.is_dirty());

    let mut other = same.as_ref().clone();
    other.extra.get_mut("untouched").unwrap()["zero"] = json!(0.0);
    let other = Rc::new(other);
    state.note_stored(Rc::clone(&other));
    assert!(
        state.external_update,
        "opaque signed zero is still a serialized change"
    );
    assert!(Rc::ptr_eq(&state.stored, &other));
    assert!(Rc::ptr_eq(&state.applied_stored.0, &same));
    assert_eq!(state.draft.options.format, FormatSerde::Locale);

    let update = state.begin_save(None).unwrap();
    assert!(update.timestamp_renderer.is_some());
    assert_eq!(update.rules, None);
    assert_eq!(update.column_override, None);
    let mut echo = other.as_ref().clone();
    let renderer = update.timestamp_renderer.unwrap();
    echo.renderers.get_mut("datazen.timestamp").unwrap().enabled = renderer.enabled;
    echo.renderers.get_mut("datazen.timestamp").unwrap().options = renderer.options;
    let echo = Rc::new(echo);
    state.note_stored(Rc::clone(&echo));
    state.note_save_ok();
    assert!(Rc::ptr_eq(&state.stored, &echo));
    assert!(Rc::ptr_eq(&state.applied_stored.0, &echo));
    assert!(!state.external_update);
    assert!(state.shows_saved());
}

#[test]
fn section_equality_keeps_the_previous_exact_applied_comparison() {
    let mut stored = stored_with_renderer(false, valid_options());
    stored.extra.insert("opaque".into(), json!(-0.0));
    let mut first = ValuePresentationSettingsSectionState::new(Rc::new(stored.clone()));
    let same = first.clone();
    assert_eq!(first, same);
    stored.extra.insert("opaque".into(), json!(0.0));
    // Only the signed zero changed, with no local edit or visible draft change.
    first.note_stored(Rc::new(stored));
    assert!(!first.external_update);
    assert_eq!(first.draft, same.draft);
    assert_ne!(first, same);
}
