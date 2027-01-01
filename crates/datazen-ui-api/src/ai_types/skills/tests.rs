use super::*;

/// The React suite (`__tests__/aiSkills.test.ts`) — T228's dependency
/// leg carries this file's two functions, so its suite ports here.
#[test]
fn defaults_and_validates_selected_stable_ids() {
    assert_eq!(
        normalize_ai_skills_settings(None).selected,
        Vec::<String>::new()
    );
    let stored = serde_json::json!({
        "enabled": true,
        "customDir": null,
        "autoUse": false,
        "selected": ["user:one", "user:one", 3],
    });
    let normalized = normalize_ai_skills_settings(Some(&stored));
    assert_eq!(normalized.selected, vec!["user:one".to_owned()]);
    assert!(normalized.enabled);
    assert!(!normalized.auto_use);
    assert_eq!(normalized.custom_dir, None);
}

#[test]
fn keeps_skill_ids_when_restoring_a_persisted_session() {
    let stored = serde_json::json!([
        { "id": "user:one", "name": "one", "source": "user", "loadedAt": "2026-01-01T00:00:00Z" },
        { "name": "legacy", "loadedAt": "2026-01-01T00:00:00Z" },
    ]);
    let loaded = normalize_loaded_skills(&stored, "2026-06-01T00:00:00Z");
    assert_eq!(
        loaded,
        vec![
            AiLoadedSkill {
                id: Some("user:one".into()),
                name: "one".into(),
                source: Some("user".into()),
                loaded_at: "2026-01-01T00:00:00Z".into(),
            },
            AiLoadedSkill {
                id: None,
                name: "legacy".into(),
                source: None,
                loaded_at: "2026-01-01T00:00:00Z".into(),
            },
        ]
    );
}

/// Beyond the React suite — the blank-name rejection and the
/// now-iso default leg.
#[test]
fn a_blank_name_dies_and_the_now_leg_backfills_loadedat() {
    let stored = serde_json::json!([
        { "name": "  " },
        { "id": 5, "name": "keep" },
        "junk",
    ]);
    let loaded = normalize_loaded_skills(&stored, "2026-06-01T00:00:00Z");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].name, "keep");
    assert_eq!(loaded[0].id, None, "a non-string id dies to None");
    assert_eq!(loaded[0].loaded_at, "2026-06-01T00:00:00Z");
}

use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

#[test]
fn skill_sources_keep_the_react_literals() {
    assert_eq!(AiSkillSource::User.as_str(), "user");
    assert_eq!(AiSkillSource::Custom.as_str(), "custom");
    for (literal, value) in [
        ("user", AiSkillSource::User),
        ("custom", AiSkillSource::Custom),
    ] {
        let parsed: AiSkillSource = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

/// The default constant is React's literal object, including the
/// explicit-null `customDir`.
#[test]
fn default_skills_settings_match_the_react_constant() {
    assert_eq!(DEFAULT_AI_SKILLS_SETTINGS.enabled, false);
    assert_eq!(DEFAULT_AI_SKILLS_SETTINGS.custom_dir, None);
    assert_eq!(DEFAULT_AI_SKILLS_SETTINGS.auto_use, false);
    assert!(DEFAULT_AI_SKILLS_SETTINGS.selected.is_empty());
    assert_eq!(
        serde_json::to_value(DEFAULT_AI_SKILLS_SETTINGS.clone()).ok(),
        Some(serde_json::json!({
            "enabled": false,
            "customDir": null,
            "autoUse": false,
            "selected": []
        }))
    );
    assert_eq!(AiSkillsSettings::default(), DEFAULT_AI_SKILLS_SETTINGS);
}

#[test]
fn a_skill_summary_round_trips_with_an_optional_version() {
    let wire = serde_json::json!({
        "id": "sql-helper",
        "name": "SQL helper",
        "description": "Writes careful SQL.",
        "source": "user",
        "path": "/home/u/.agents/skills/sql-helper/SKILL.md"
    });
    let summary: AiSkillSummary = decode(wire.clone());
    assert_eq!(summary.source, AiSkillSource::User);
    assert_eq!(summary.version, None);
    assert_eq!(serde_json::to_value(&summary).ok(), Some(wire));

    let with_version: AiSkillSummary = decode(serde_json::json!({
        "id": "sql-helper",
        "name": "SQL helper",
        "description": "Writes careful SQL.",
        "source": "custom",
        "path": "/opt/skills/sql-helper/SKILL.md",
        "version": "1.2.0"
    }));
    assert_eq!(with_version.source, AiSkillSource::Custom);
    assert_eq!(with_version.version.as_deref(), Some("1.2.0"));
}

#[test]
fn skill_content_flattens_the_summary_fields_on_the_wire() {
    let wire = serde_json::json!({
        "id": "sql-helper",
        "name": "SQL helper",
        "description": "Writes careful SQL.",
        "source": "user",
        "path": "/home/u/.agents/skills/sql-helper/SKILL.md",
        "version": "1.2.0",
        "content": "---\nname: SQL helper\n---\nBody.",
        "resources": ["refs/schema.md"],
        "metadata": { "license": "MIT", "author": "u" }
    });
    let content: AiSkillContent = decode(wire.clone());
    assert_eq!(content.source, AiSkillSource::User);
    assert_eq!(content.version.as_deref(), Some("1.2.0"));
    assert_eq!(content.resources, vec!["refs/schema.md".to_string()]);
    assert_eq!(
        content.metadata.get("license").map(String::as_str),
        Some("MIT")
    );
    // The flattened base round-trips at the top level, not nested.
    assert_eq!(serde_json::to_value(&content).ok(), Some(wire));
}
