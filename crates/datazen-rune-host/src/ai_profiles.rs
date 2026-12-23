//! Encrypted native model profiles. UI reads receive no stored API keys.
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use datazen::connection_import::{decrypt_field, encrypt_field};
use datazen_ui_api::{
    is_local_cli_provider,
    native_ai_profiles::{NativeAiProfileEdit, NativeAiProfileError as Error, NativeAiProfiles},
    AiMemorySettings, AiModelProfile, AiProviderType, AiSettingsConfig, AiSkillsSettings,
};

use crate::secrets::{load_ai_profile_key, resolve_key_backend, KeyBackend};

const PROFILE_LIMIT: usize = 128;
const FILE_SIZE_LIMIT: u64 = 1024 * 1024;

#[derive(Clone)]
pub(crate) struct NativeAiProfileStore {
    dir: PathBuf,
    key_backend: KeyBackend,
}

impl NativeAiProfileStore {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("ai"),
            key_backend: resolve_key_backend(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_file_key(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("ai"),
            key_backend: KeyBackend::File,
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.join("profiles.enc")
    }

    fn read(&self) -> Result<Option<(AiSettingsConfig, [u8; 32])>, Error> {
        let file = match File::open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Error::Unreadable),
        };
        let mut encrypted = String::new();
        file.take(FILE_SIZE_LIMIT + 1)
            .read_to_string(&mut encrypted)
            .map_err(|_| Error::Unreadable)?;
        if encrypted.len() as u64 > FILE_SIZE_LIMIT {
            return Err(Error::Unreadable);
        }
        let key = load_ai_profile_key(&self.dir, self.key_backend, false)
            .map_err(|_| Error::Unreadable)?;
        let value = decrypt_field(&encrypted, &key).map_err(|_| Error::Unreadable)?;
        let settings: AiSettingsConfig =
            serde_json::from_str(&value).map_err(|_| Error::Unreadable)?;
        let mut ids = std::collections::HashSet::new();
        if settings.profiles.len() > PROFILE_LIMIT
            || !settings
                .profiles
                .iter()
                .all(|profile| valid_profile(profile) && ids.insert(&profile.id))
            || (!settings.profiles.is_empty()
                && !settings
                    .profiles
                    .iter()
                    .any(|p| p.id == settings.active_profile_id))
        {
            return Err(Error::Unreadable);
        }
        Ok(Some((settings, key)))
    }

    pub(crate) fn profiles(&self) -> NativeAiProfiles {
        let settings = self
            .read()?
            .map(|(settings, _)| settings)
            .unwrap_or_else(empty);
        Ok(redacted(settings))
    }

    pub(crate) fn active_provider(&self) -> Result<Option<datazen::ai::AiProviderConfig>, Error> {
        self.active_model_profile()
            .map(|profile| profile.as_ref().map(Into::into))
    }

    pub(crate) fn active_model_profile(
        &self,
    ) -> Result<Option<datazen::ai::AiModelProfile>, Error> {
        let Some((settings, _)) = self.read()? else {
            return Ok(None);
        };
        let Some(profile) = settings
            .profiles
            .into_iter()
            .find(|profile| profile.id == settings.active_profile_id)
        else {
            return Ok(None);
        };
        let wire = serde_json::to_value(profile).map_err(|_| Error::Unreadable)?;
        serde_json::from_value(wire)
            .map(Some)
            .map_err(|_| Error::Unreadable)
    }

    pub(crate) fn edit(&self, edit: NativeAiProfileEdit) -> NativeAiProfiles {
        fs::create_dir_all(&self.dir).map_err(|_| Error::Unwritable)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("profiles.lock"))
            .map_err(|_| Error::Unwritable)?;
        lock.try_lock().map_err(|_| Error::Unwritable)?;
        let (mut settings, old_key) = match self.read()? {
            Some((settings, key)) => (settings, Some(key)),
            None => (empty(), None),
        };
        apply_edit(&mut settings, edit)?;
        let key = match old_key {
            Some(key) => key,
            None => load_ai_profile_key(&self.dir, self.key_backend, true)
                .map_err(|_| Error::Unwritable)?,
        };
        let value = serde_json::to_string(&settings).map_err(|_| Error::Invalid)?;
        let encrypted = encrypt_field(&value, &key).map_err(|_| Error::Unwritable)?;
        if encrypted.len() as u64 > FILE_SIZE_LIMIT {
            return Err(Error::Invalid);
        }
        let mut staged =
            tempfile::NamedTempFile::new_in(&self.dir).map_err(|_| Error::Unwritable)?;
        staged
            .write_all(encrypted.as_bytes())
            .map_err(|_| Error::Unwritable)?;
        staged.as_file().sync_all().map_err(|_| Error::Unwritable)?;
        staged.persist(self.path()).map_err(|_| Error::Unwritable)?;
        Ok(redacted(settings))
    }
}

fn empty() -> AiSettingsConfig {
    AiSettingsConfig {
        active_profile_id: String::new(),
        profiles: Vec::new(),
        global_instructions: String::new(),
        prompt_templates: Vec::new(),
        memory: AiMemorySettings::default(),
        skills: None,
    }
}

fn valid_profile(profile: &AiModelProfile) -> bool {
    !profile.id.trim().is_empty()
        && !profile.name.trim().is_empty()
        && (!profile.model.trim().is_empty()
            || is_local_cli_provider(profile.provider_type.as_str()))
}

fn redacted(mut settings: AiSettingsConfig) -> AiSettingsConfig {
    for profile in &mut settings.profiles {
        profile.api_key = None;
    }
    settings
}

fn custom_protocol(profile: &AiModelProfile) -> Option<&serde_json::Value> {
    profile
        .extra
        .as_ref()
        .and_then(|extra| extra.get("protocol"))
}

fn apply_edit(settings: &mut AiSettingsConfig, edit: NativeAiProfileEdit) -> Result<(), Error> {
    let edit = match edit {
        NativeAiProfileEdit::SaveContext {
            expected_instructions,
            expected_templates,
            instructions,
            templates,
        } => {
            if settings.global_instructions != expected_instructions
                || settings.prompt_templates != expected_templates
            {
                return Err(Error::Stale);
            }
            let mut ids = std::collections::HashSet::new();
            if instructions.len() > 4096
                || templates.len() > 128
                || templates.iter().any(|t| {
                    t.id.is_empty()
                        || !ids.insert(&t.id)
                        || t.name.trim().is_empty()
                        || t.content.trim().is_empty()
                        || t.content.len() > 8192
                })
                || templates.iter().map(|t| t.content.len()).sum::<usize>() > 16384
            {
                return Err(Error::Invalid);
            }
            settings.global_instructions = instructions;
            settings.prompt_templates = templates;
            return Ok(());
        }
        NativeAiProfileEdit::SaveSkills {
            expected_skills,
            skills,
        } => {
            if settings.skills != expected_skills {
                return Err(Error::Stale);
            }
            let mut ids = std::collections::HashSet::new();
            if skills
                .custom_dir
                .as_ref()
                .is_some_and(|dir| dir.len() > 4096 || dir.chars().any(char::is_control))
                || skills.selected.len() > 128
                || skills.selected.iter().any(|id| {
                    id.trim().is_empty()
                        || id.len() > 512
                        || id.chars().any(char::is_control)
                        || !ids.insert(id)
                })
            {
                return Err(Error::Invalid);
            }
            settings.skills = Some(skills);
            return Ok(());
        }
        NativeAiProfileEdit::SaveMemory {
            expected_memory,
            memory,
        } => {
            if settings.memory != expected_memory {
                return Err(Error::Stale);
            }
            settings.memory = memory;
            return Ok(());
        }
        other => other,
    };
    let mut new_default = None;
    let new_id = || uuid::Uuid::new_v4().to_string();
    let profiles = &mut settings.profiles;
    match edit {
        NativeAiProfileEdit::Save {
            mut profile,
            existing_id,
        } => {
            profile.name = profile.name.trim().to_owned();
            profile.model = profile.model.trim().to_owned();
            profile.id = existing_id.clone().unwrap_or_else(new_id);
            if !valid_profile(&profile) {
                return Err(Error::Invalid);
            }
            if profile.is_default == Some(true) {
                new_default = Some(profile.id.clone());
            }
            if let Some(id) = existing_id {
                let current = profiles
                    .iter_mut()
                    .find(|row| row.id == id)
                    .ok_or(Error::Stale)?;
                // A blank password field retains the previous key only for
                // the same provider, endpoint, and custom protocol.
                if profile.api_key.is_none()
                    && profile.provider_type == current.provider_type
                    && profile.endpoint == current.endpoint
                    && (profile.provider_type != AiProviderType::Custom
                        || custom_protocol(&profile) == custom_protocol(current))
                {
                    profile.api_key = current.api_key.take();
                }
                *current = profile;
            } else {
                if profiles.len() >= PROFILE_LIMIT {
                    return Err(Error::Invalid);
                }
                profiles.push(profile);
            }
        }
        NativeAiProfileEdit::SaveContext { .. } => return Err(Error::Invalid),
        NativeAiProfileEdit::SaveSkills { .. } => return Err(Error::Invalid),
        NativeAiProfileEdit::SaveMemory { .. } => return Err(Error::Invalid),
        NativeAiProfileEdit::Duplicate(id) => {
            if profiles.len() >= PROFILE_LIMIT {
                return Err(Error::Invalid);
            }
            let mut copy = profiles
                .iter()
                .find(|row| row.id == id)
                .ok_or(Error::Stale)?
                .clone();
            copy.id = new_id();
            copy.name.push_str(" (Copy)");
            copy.is_default = Some(false);
            profiles.push(copy);
        }
        NativeAiProfileEdit::SetDefault(id) => {
            if !profiles.iter().any(|row| row.id == id) {
                return Err(Error::Stale);
            }
            new_default = Some(id);
        }
        NativeAiProfileEdit::Delete(id) => {
            let index = profiles
                .iter()
                .position(|row| row.id == id)
                .ok_or(Error::Stale)?;
            profiles.remove(index);
        }
    }
    if let Some(id) = new_default {
        for profile in &mut *profiles {
            profile.is_default = Some(profile.id == id);
        }
        settings.active_profile_id = id;
    } else if !profiles
        .iter()
        .any(|row| row.id == settings.active_profile_id)
    {
        settings.active_profile_id = profiles
            .first()
            .map(|row| row.id.clone())
            .unwrap_or_default();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}

// The settings adapter must opt into these actions; opening/saving a form must never dispatch one.
#[path = "ai_profiles/model_actions/transport.rs"]
mod model_action_transport;
pub(crate) mod model_actions;
pub(crate) mod official_catalog;

pub(crate) fn begin_local_model_action(
    request: datazen_ui_api::native_ai_profiles::LocalModelAction,
) -> Option<datazen_ui_api::native_ai_profiles::LocalModelDelivery> {
    use datazen_ui_api::native_ai_profiles::{
        LocalModelAction as Request, LocalModelReply as Reply,
    };
    use model_actions::{Action, Draft, ModelActions, Outcome, Owner, OLLAMA};
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    let (action, model) = match &request {
        Request::Fetch => (Action::Fetch, ""),
        Request::Validate(model) => (Action::Validate, model.as_str()),
    };
    let owner = Owner {
        mount: 1,
        revision: 1,
    }; // Per-dispatch worker, not a shared dialog owner.
    let mut guard = ModelActions::default();
    let job = guard
        .click(
            owner,
            action,
            Draft {
                is_ollama: true,
                endpoint: Some(OLLAMA),
                model,
                uses_secret: false,
                has_extra: false,
            },
        )
        .ok()?;
    BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .ok()?;
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let lease = Release;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("settings-model-action".into())
        .spawn(move || {
            let _lease = lease;
            let reply = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()
                .and_then(|rt| guard.finish(owner, job.ticket, rt.block_on(job.execute())))
                .and_then(Result::ok);
            let _ = tx.send(match reply {
                Some(Outcome::Models(v)) => Reply::Models(v),
                Some(Outcome::CatalogReachable) => Reply::CatalogReachable,
                None => Reply::Unavailable,
            });
        })
        .ok()?;
    Some(rx)
}
