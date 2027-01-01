use super::*;

fn fixture_profile() -> AiModelProfile {
    serde_json::from_value(serde_json::json!({
        "id": "", "name": "Fixture model", "model": "fixture", "providerType": "open_ai",
        "apiKey": "fixture-secret", "safetyGate": {
            "redactCredentials": true, "dataEgressLevel": "strict", "maxSampleRows": 0,
            "dbToolPolicy": "disabled", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
            "maxContextBytes": 1024, "maxToolRounds": 1, "maxToolTokens": 1024,
            "maxToolResultBytes": 1024, "maxToolDurationSecs": 30, "apiRetries": 0
        }
    }))
    .unwrap()
}

#[test]
fn context_save_is_encrypted_and_rejects_stale_writes() {
    let dir = tempfile::tempdir().unwrap();
    let store = NativeAiProfileStore {
        dir: dir.path().to_owned(),
        key_backend: KeyBackend::File,
    };
    let edit = |expected: &str, next: &str| NativeAiProfileEdit::SaveContext {
        expected_instructions: expected.to_owned(),
        expected_templates: Vec::new(),
        instructions: next.to_owned(),
        templates: Vec::new(),
    };
    store.edit(edit("", "synthetic instructions")).unwrap();
    let bytes = fs::read_to_string(store.path()).unwrap();
    assert!(!bytes.contains("synthetic instructions"));
    assert_eq!(store.edit(edit("", "overwrite")), Err(Error::Stale));
    assert_eq!(
        store.edit(edit("synthetic instructions", &"x".repeat(4097))),
        Err(Error::Invalid)
    );
    assert_eq!(fs::read_to_string(store.path()).unwrap(), bytes);
    assert_eq!(
        store.profiles().unwrap().global_instructions,
        "synthetic instructions"
    );
}

#[test]
fn skills_settings_are_encrypted_stale_guarded_and_preserve_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let store = NativeAiProfileStore {
        dir: dir.path().to_owned(),
        key_backend: KeyBackend::File,
    };
    let skills = AiSkillsSettings {
        enabled: true,
        custom_dir: Some("/synthetic/skills".into()),
        auto_use: false,
        selected: vec!["user:alpha".into()],
    };
    store
        .edit(NativeAiProfileEdit::SaveSkills {
            expected_skills: None,
            skills: skills.clone(),
        })
        .unwrap();
    let bytes = fs::read(store.path()).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("synthetic/skills"));
    assert!(!text.contains("user:alpha"));
    assert_eq!(store.profiles().unwrap().skills, Some(skills.clone()));
    assert_eq!(
        store.edit(NativeAiProfileEdit::SaveSkills {
            expected_skills: None,
            skills: AiSkillsSettings {
                enabled: false,
                ..skills.clone()
            },
        }),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    assert_eq!(store.profiles().unwrap().skills, Some(skills));
}

#[test]
fn skills_settings_reject_control_paths_and_duplicate_ids() {
    let mut settings = empty();
    let path = AiSkillsSettings {
        enabled: true,
        custom_dir: Some("/synthetic/\nskills".into()),
        auto_use: false,
        selected: Vec::new(),
    };
    assert_eq!(
        apply_edit(
            &mut settings,
            NativeAiProfileEdit::SaveSkills {
                expected_skills: None,
                skills: path,
            }
        ),
        Err(Error::Invalid)
    );
    let duplicate = AiSkillsSettings {
        enabled: true,
        custom_dir: None,
        auto_use: false,
        selected: vec!["user:a".into(), "user:a".into()],
    };
    assert_eq!(
        apply_edit(
            &mut settings,
            NativeAiProfileEdit::SaveSkills {
                expected_skills: None,
                skills: duplicate,
            }
        ),
        Err(Error::Invalid)
    );
}

#[test]
fn memory_settings_are_encrypted_stale_guarded_and_preserve_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let store = NativeAiProfileStore {
        dir: dir.path().to_owned(),
        key_backend: KeyBackend::File,
    };
    let memory = AiMemorySettings {
        enabled: true,
        auto_learn: true,
        cloud_policy: datazen_ui_api::AiMemoryCloudPolicy::DisableCloud,
        privacy_acknowledged: true,
    };
    store
        .edit(NativeAiProfileEdit::SaveMemory {
            expected_memory: AiMemorySettings::default(),
            memory: memory.clone(),
        })
        .unwrap();

    let bytes = fs::read(store.path()).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    assert!(!text.contains("disable_cloud"));
    assert_eq!(store.profiles().unwrap().memory, memory);
    assert_eq!(
        store.edit(NativeAiProfileEdit::SaveMemory {
            expected_memory: AiMemorySettings::default(),
            memory: AiMemorySettings::default(),
        }),
        Err(Error::Stale)
    );
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    assert_eq!(store.profiles().unwrap().memory, memory);
}

#[test]
fn blank_key_is_not_reused_after_changing_custom_protocol() {
    let mut profile = fixture_profile();
    profile.provider_type = AiProviderType::Custom;
    profile.endpoint = Some("http://127.0.0.1:1".to_owned());
    profile.extra = Some(serde_json::json!({"protocol": "open_ai"}));
    let mut settings = empty();
    apply_edit(
        &mut settings,
        NativeAiProfileEdit::Save {
            profile,
            existing_id: None,
        },
    )
    .unwrap();

    let mut profile = redacted(settings.clone()).profiles.remove(0);
    let existing_id = Some(profile.id.clone());
    profile.extra = Some(serde_json::json!({"protocol": "anthropic"}));
    apply_edit(
        &mut settings,
        NativeAiProfileEdit::Save {
            profile,
            existing_id,
        },
    )
    .unwrap();
    assert_eq!(settings.profiles[0].api_key, None);
}

#[test]
fn encrypted_profile_settings_redact_and_fail_closed_without_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = NativeAiProfileStore {
        dir: dir.path().to_owned(),
        key_backend: KeyBackend::File,
    };
    let profile = fixture_profile();
    assert!(store.profiles().unwrap().profiles.is_empty());
    assert!(!store.path().exists());
    let saved = store
        .edit(NativeAiProfileEdit::Save {
            profile,
            existing_id: None,
        })
        .unwrap();
    assert!(saved.profiles[0].api_key.is_none());
    assert!(!saved.active_profile_id.is_empty());
    let saved_bytes = fs::read(store.path()).unwrap();
    let saved_text = std::str::from_utf8(&saved_bytes).unwrap();
    assert!(!saved_text.contains("fixture-secret"));
    assert!(!saved_text.contains("Fixture model"));
    assert_eq!(store.profiles().unwrap(), saved);
    assert_eq!(
        store.read().unwrap().unwrap().0.profiles[0]
            .api_key
            .as_deref(),
        Some("fixture-secret")
    );
    let mut edited = saved.profiles[0].clone();
    edited.name = "Renamed model".to_owned();
    let edited_id = Some(edited.id.clone());
    store
        .edit(NativeAiProfileEdit::Save {
            profile: edited,
            existing_id: edited_id,
        })
        .unwrap();
    assert_eq!(
        store.read().unwrap().unwrap().0.profiles[0]
            .api_key
            .as_deref(),
        Some("fixture-secret"),
    );

    let saved_bytes = fs::read(store.path()).unwrap();
    fs::remove_file(dir.path().join(".key")).unwrap();
    assert_eq!(store.profiles(), Err(Error::Unreadable));
    assert_eq!(
        store.edit(NativeAiProfileEdit::Delete(saved.active_profile_id)),
        Err(Error::Unreadable)
    );
    assert_eq!(fs::read(store.path()).unwrap(), saved_bytes);
    assert!(!dir.path().join(".key").exists());
}
