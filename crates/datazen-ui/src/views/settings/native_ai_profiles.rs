use crate::ui::button::KeyedButton;
use datazen_ui_api::native_ai_profiles::ContextOpenStatus;
use datazen_ui_api::{
    native_ai_profiles::{NativeAiProfileEdit, NativeAiProfileError, NativeAiProfiles},
    AiModelProfile, AiSettingsConfig, ProviderListItem,
};
use rune::{El, TextEdit};

use super::{
    ai::{
        ai_context_settings::AiContextState,
        model_profile_dialog::{
            ModelProfileDialog, ModelProfileDialogHost, ModelProfileDialogSlots,
        },
        model_profile_form::{native_profile_slots, ModelFormSelect},
        use_model_profile_draft::ModelProfileDraft,
    },
    ai_settings_section::{AiSettingsSection, AiSettingsSectionState, EgressToggle},
};
use crate::{i18n::t, AppState};

#[path = "native_ai_context_settings.rs"]
mod context_settings;
#[path = "native_ai_memory.rs"]
mod memory;
#[path = "native_skill_inventory.rs"]
mod skill_inventory;
#[path = "native_ai_tool_bridge.rs"]
mod tool_bridge;

#[derive(Default)]
pub(crate) struct NativeAiSettings {
    skills: skill_inventory::Panel,
    tool_bridge: tool_bridge::Panel,
    memory: super::memory_section_state::MemorySectionState,
    model_delivery: Option<datazen_ui_api::native_ai_profiles::LocalModelDelivery>,
    model_validating: bool,
    catalog_reachable: bool,
    model_action_failed: bool,
    fetched_models: Vec<datazen_ui_api::ModelInfo>,
    settings: Option<AiSettingsConfig>,
    error: Option<NativeAiProfileError>,
    view: AiSettingsSectionState,
    draft: ModelProfileDraft,
    dropdown: Option<ModelFormSelect>,
    open_epoch: u64,
    context: AiContextState,
    context_mount_generation: u64,
    context_mount: Option<u64>,
    context_status: Option<ContextOpenStatus>,
    context_picker_pending: bool,
    context_dir_picker_generation: u64,
    context_dir_picker_pending: bool,
    context_directory_draft: Option<String>,
    context_directory_active: Option<String>,
    context_directory_refused: bool,
    unmounted_context_field: Option<TextEdit>,
    unmounted_skills_dir: Option<TextEdit>,
    unmounted_memory_subject: TextEdit,
    unmounted_memory_content: TextEdit,
}

impl NativeAiSettings {
    fn retire_model_actions(&mut self) {
        self.model_delivery = None;
        self.model_validating = false;
        self.catalog_reachable = false;
        self.model_action_failed = false;
        self.fetched_models.clear();
    }

    fn allows_local_models(&self, validate: bool) -> bool {
        let draft = &self.draft;
        if !self.view.dialog_open
            || self.view.editing_profile.is_some()
            || !draft.is_ollama()
            || !draft.api_key.text.is_empty()
            || draft
                .extra
                .as_ref()
                .is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
        {
            return false;
        }
        let endpoint = draft.endpoint.text.trim();
        let local_endpoint = endpoint == "http://127.0.0.1:11434/v1";
        if validate {
            let id = &draft.model.text;
            (local_endpoint || endpoint.is_empty())
                && !id.is_empty()
                && id.len() <= 256
                && id.as_str() == id.trim()
                && !id.chars().any(char::is_control)
        } else {
            local_endpoint
        }
    }
    pub(crate) fn configured(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|settings| !settings.profiles.is_empty())
    }

    pub(crate) fn memory_enabled(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(|settings| settings.memory.enabled)
    }

    fn apply(&mut self, result: NativeAiProfiles) -> bool {
        match result {
            Ok(settings) => {
                let changed =
                    self.error.take().is_some() || self.settings.as_ref() != Some(&settings);
                if self
                    .settings
                    .as_ref()
                    .is_none_or(|old| old.memory != settings.memory)
                {
                    self.memory.resync_memory(&settings.memory);
                }
                if self
                    .settings
                    .as_ref()
                    .is_none_or(|old| old.skills != settings.skills)
                {
                    self.skills.sync_settings(settings.skills.as_ref());
                }
                if self.settings.as_ref().is_none_or(|old| {
                    old.global_instructions != settings.global_instructions
                        || old.prompt_templates != settings.prompt_templates
                }) {
                    self.context = AiContextState::from_config(
                        &settings.global_instructions,
                        &settings.prompt_templates,
                    );
                }
                self.settings = Some(settings);
                changed
            }
            Err(error) => {
                let changed = self.settings.take().is_some() || self.error != Some(error);
                self.error = Some(error);
                changed
            }
        }
    }

    fn error_label(&self) -> Option<&'static str> {
        self.error.map(|error| {
            t(match error {
                NativeAiProfileError::Unsupported | NativeAiProfileError::Unreadable => {
                    "settings.ai.nativeModelReadFailed"
                }
                NativeAiProfileError::Unwritable => "settings.ai.nativeModelSaveFailed",
                NativeAiProfileError::Invalid => "settings.ai.nativeModelInvalid",
                NativeAiProfileError::Stale => "settings.ai.nativeModelMissing",
            })
        })
    }
}

fn owns_model_settings(state: &AppState) -> bool {
    state.in_settings_section("ai") && state.desktop.supports_native_ai_profiles()
}

impl AppState {
    fn start_local_models(&mut self, validate: bool) {
        use datazen_ui_api::native_ai_profiles::LocalModelAction;
        if !owns_model_settings(self) || !self.desktop.supports_local_model_actions() {
            return;
        }
        let ui = &mut self.ai.native_ai_profiles;
        if ui.model_delivery.is_some() || !ui.allows_local_models(validate) {
            return;
        }
        let request = if validate {
            LocalModelAction::Validate(ui.draft.model.text.clone())
        } else {
            LocalModelAction::Fetch
        };
        ui.catalog_reachable = false;
        if !validate {
            ui.fetched_models.clear();
        }
        ui.model_validating = validate;
        ui.model_delivery = self.desktop.begin_local_model_action(request);
        ui.model_action_failed = ui.model_delivery.is_none();
    }

    fn poll_local_models(&mut self, tx: &mut rune::Tx) -> bool {
        use datazen_ui_api::native_ai_profiles::LocalModelReply as Reply;
        let owns = owns_model_settings(self);
        let ui = &mut self.ai.native_ai_profiles;
        let Some(rx) = &ui.model_delivery else {
            return false;
        };
        if !owns || !ui.allows_local_models(ui.model_validating) {
            ui.retire_model_actions();
            return true;
        }
        let reply = match rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                tx.wake_after(std::time::Duration::from_millis(50));
                return false;
            }
            Err(_) => Reply::Unavailable,
            Ok(v) => v,
        };
        ui.model_delivery = None;
        match (ui.model_validating, reply) {
            (false, Reply::Models(ids)) => {
                ui.fetched_models = ids
                    .into_iter()
                    .map(|id| datazen_ui_api::ModelInfo {
                        display_name: id.clone(),
                        id,
                        context_window: 0,
                        supports_streaming: true,
                        supports_tools: false,
                    })
                    .collect()
            }
            (true, Reply::CatalogReachable) => ui.catalog_reachable = true,
            _ => ui.model_action_failed = true,
        }
        true
    }

    pub(crate) fn refresh_native_ai_profile_snapshot(&mut self) -> bool {
        if !self.desktop.supports_native_ai_profiles() {
            return false;
        }
        self.ai.native_ai_profiles
            .apply(self.desktop.read_native_ai_profiles())
    }

    pub(crate) fn refresh_native_ai_profiles(&mut self) -> bool {
        if !self.desktop.supports_native_ai_profiles() {
            return false;
        }
        let context_changed = context_settings::refresh(self);
        let profile_changed = self.refresh_native_ai_profile_snapshot();
        let bridge_changed = tool_bridge::refresh(self);
        let memory_changed = memory::refresh(self);
        profile_changed || bridge_changed || memory_changed || context_changed
    }

    pub(crate) fn poll_settings_context_open(&mut self, tx: &mut rune::Tx) -> bool {
        let feedback_changed = context_settings::expire_saved_feedback(self, tx.clock());
        let models_changed = self.poll_local_models(tx);
        if !owns_model_settings(self) || !self.desktop.supports_ai_context_open() {
            return self.retire_settings_context_open() || models_changed || feedback_changed;
        }
        let ui = &mut self.ai.native_ai_profiles;
        if ui.context_mount.is_none() {
            let Some(id) = ui.context_mount_generation.checked_add(1) else {
                return feedback_changed;
            };
            ui.context_mount_generation = id;
            ui.context_mount = Some(id);
            return true;
        }
        if ui.context_status != Some(ContextOpenStatus::Pending) {
            return models_changed || feedback_changed;
        }
        let status = self.desktop.poll_ai_context_open(ui.context_mount.unwrap());
        if status == ContextOpenStatus::Pending {
            tx.wake_after(std::time::Duration::from_millis(50));
            return models_changed || feedback_changed;
        }
        ui.context_status = Some(status);
        true
    }

    fn retire_settings_context_open(&mut self) -> bool {
        let Some(id) = self.ai.native_ai_profiles.context_mount.take() else {
            return false;
        };
        self.desktop.retire_ai_context_open(id);
        self.ai.native_ai_profiles.context_status = None;
        self.ai.native_ai_profiles.context_picker_pending = false;
        self.ai.native_ai_profiles.context_directory_draft = None;
        self.ai.native_ai_profiles.context_directory_active = None;
        self.ai.native_ai_profiles.context_directory_refused = false;
        true
    }

    pub(crate) fn compact_workflow_available(&self) -> bool {
        self.ai.native_ai_profiles.configured() || self.ai.ai_chat_panel.is_configured()
    }

    pub(crate) fn retire_native_ai_profile_dialog(&mut self) -> bool {
        let was_open = self.ai.native_ai_profiles.view.dialog_open;
        if was_open {
            self.close_model_profile_dialog();
        }
        let picker_changed = context_settings::retire_picker(self);
        self.retire_settings_context_open() || was_open || picker_changed
    }

    fn open_native_ai_profile_dialog(&mut self, profile: Option<AiModelProfile>) {
        if !owns_model_settings(self) {
            return;
        }
        let ui = &mut self.ai.native_ai_profiles;
        if profile.as_ref().is_some_and(|profile| {
            !ui.settings
                .as_ref()
                .is_some_and(|settings| settings.profiles.contains(profile))
        }) {
            return;
        }
        ui.retire_model_actions();
        ui.open_epoch = ui.open_epoch.wrapping_add(1);
        ui.error = None;
        ui.dropdown = None;
        ui.draft.reseed(profile.as_ref(), "", &[]);
        match profile {
            Some(profile) => ui.view.begin_edit_model(profile),
            None => ui.view.begin_add_model(),
        }
    }

    fn edit_native_ai_profiles(&mut self, edit: NativeAiProfileEdit) -> bool {
        if !owns_model_settings(self) {
            return false;
        }
        match self.desktop.edit_native_ai_profiles(edit) {
            Ok(settings) => {
                self.ai.native_ai_profiles.apply(Ok(settings));
                true
            }
            Err(error) => {
                self.ai.native_ai_profiles.error = Some(error);
                false
            }
        }
    }
}

impl ModelProfileDialogHost for AppState {
    fn model_profile_dialog_draft(&mut self) -> &mut ModelProfileDraft {
        self.ai.native_ai_profiles.retire_model_actions();
        &mut self.ai.native_ai_profiles.draft
    }

    fn model_profile_dialog_providers(&self) -> Vec<ProviderListItem> {
        Vec::new()
    }

    fn save_model_profile(&mut self, profile: AiModelProfile) -> bool {
        if !self.ai.native_ai_profiles.view.dialog_open {
            return false;
        }
        let existing_id = self
            .ai.native_ai_profiles
            .view
            .editing_profile
            .as_ref()
            .map(|row| row.id.clone());
        self.edit_native_ai_profiles(NativeAiProfileEdit::Save {
            profile,
            existing_id,
        })
    }

    fn close_model_profile_dialog(&mut self) {
        let ui = &mut self.ai.native_ai_profiles;
        ui.retire_model_actions();
        ui.view.close_model_dialog();
        ui.view.editing_profile = None;
        ui.draft = ModelProfileDraft::default();
        ui.dropdown = None;
        ui.error = None;
    }
}

fn save_context(s: &mut AppState) {
    let ui = &s.ai.native_ai_profiles;
    let Some(settings) = &ui.settings else { return };
    let Some((instructions, templates)) = ui.context.save_payload() else {
        return;
    };
    let edit = NativeAiProfileEdit::SaveContext {
        expected_instructions: settings.global_instructions.clone(),
        expected_templates: settings.prompt_templates.clone(),
        instructions: instructions.to_owned(),
        templates: templates.to_vec(),
    };
    s.edit_native_ai_profiles(edit);
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let ui = &state.ai.native_ai_profiles;
    let context = ui
        .settings
        .as_ref()
        .map(|_| context_settings::view(state, dark, layer));
    let memory = state
        .desktop
        .supports_native_ai_memory_management()
        .then(|| memory::view(state, dark, layer));
    let body = context_settings::wire(
        AiSettingsSection::new("settings-native-ai", &ui.view)
            .context_dir_saved(ui.view.context_dir_saved_until.is_some()),
    )
    .strict_egress(state.desktop.read_native_ai_strict_egress().ok())
    .skills_section(skill_inventory::view(state, dark, layer))
    .tool_bridge_section(tool_bridge::view(state, dark, layer))
    .memory_section(memory)
    .context_settings(context)
    .settings_config(ui.settings.as_ref())
    .is_configured(ui.configured())
    .config_error(ui.error_label())
    .on_add_model(|s: &mut AppState| s.open_native_ai_profile_dialog(None))
    .on_edit_model(|s, profile| s.open_native_ai_profile_dialog(Some(profile)))
    .on_duplicate_model(|s, id| {
        s.edit_native_ai_profiles(NativeAiProfileEdit::Duplicate(id));
    })
    .on_set_default(|s, id| {
        s.edit_native_ai_profiles(NativeAiProfileEdit::SetDefault(id));
    })
    .on_delete_model(|s, id| {
        s.edit_native_ai_profiles(NativeAiProfileEdit::Delete(id));
    })
    .on_toggle_strict_egress(|s, enabled, title, message| {
        if !owns_model_settings(s) {
            return;
        }
        let current = s.desktop.read_native_ai_strict_egress().ok();
        match s
            .ai.native_ai_profiles
            .view
            .toggle_strict_egress_with_copy(enabled, current, &title, &message)
        {
            EgressToggle::NeedsConfirm(_) => {}
            EgressToggle::Apply(value) => {
                s.settings.settings_error = s.desktop.write_native_ai_strict_egress(value).err();
            }
        }
    })
    .on_egress_confirm_resolved(|s, confirmed| {
        if owns_model_settings(s) && s.ai.native_ai_profiles.view.resolve_egress_confirm(confirmed) {
            s.settings.settings_error = s.desktop.write_native_ai_strict_egress(false).err();
        }
    })
    .model_dialog(|s, _, layer| {
        ModelProfileDialog::new(dialog_slots(s))
            .catalog_connection_test(|s| s.ai.native_ai_profiles.retire_model_actions())
            .build(s, layer)
    })
    .build(state, dark, layer);
    let Some(owner) = ui.context_mount else {
        return body;
    };
    let kit = crate::ui::kit::kit(dark);
    let mut action = rune_kit::Button::new(t("context.openDir"));
    if ui.context_status != Some(ContextOpenStatus::Pending) {
        action = action.on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            if !owns_model_settings(s)
                || !s.desktop.supports_ai_context_open()
                || s.ai.native_ai_profiles.context_mount != Some(owner)
                || s.ai.native_ai_profiles.context_status == Some(ContextOpenStatus::Pending)
            {
                return;
            }
            s.ai.native_ai_profiles.context_status = Some(s.desktop.begin_ai_context_open(owner));
            tx.wake_after(std::time::Duration::from_millis(50));
        });
    }
    let mut row = rune::row()
        .w_full()
        .gap(8.)
        .child(action.build_keyed(&kit, "settings-native-ai-open-context"));
    if let Some(status) = ui.context_status {
        let key = match status {
            ContextOpenStatus::Pending => "settings.ai.contextPending",
            ContextOpenStatus::Cancelled => "settings.ai.contextCancelled",
            ContextOpenStatus::Accepted => "settings.ai.contextAccepted",
            ContextOpenStatus::Refused => "settings.ai.contextRefused",
        };
        row = row.child(rune::text(t(key)).key("settings-native-ai-open-context-status"));
    }
    let durable = state.desktop.supports_ai_context_durable_directory();
    if state.desktop.supports_ai_context_session_directory() {
        let mut browse = rune_kit::Button::new(t("settings.ai.contextBrowse"));
        if !ui.context_picker_pending && ui.context_status != Some(ContextOpenStatus::Pending) {
            browse = browse.on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !owns_model_settings(s)
                    || !s.desktop.supports_ai_context_session_directory()
                    || s.ai.native_ai_profiles.context_mount != Some(owner)
                    || s.ai.native_ai_profiles.context_picker_pending
                {
                    return;
                }
                s.ai.native_ai_profiles.context_picker_pending = true;
                tx.open_folder(
                    rune::FileDialogOptions {
                        title: t("settings.ai.contextBrowse").to_owned(),
                        ..Default::default()
                    },
                    move |s: &mut AppState, outcome, _| {
                        if !owns_model_settings(s)
                            || s.ai.native_ai_profiles.context_mount != Some(owner)
                        {
                            return;
                        }
                        let ui = &mut s.ai.native_ai_profiles;
                        ui.context_picker_pending = false;
                        match outcome {
                            Ok(None) => {}
                            Ok(Some(path)) => {
                                let label = path.to_string_lossy().into_owned();
                                let staged =
                                    s.desktop.stage_ai_context_session_directory(owner, path);
                                ui.context_directory_draft = staged.then_some(label);
                                ui.context_directory_refused = !staged;
                            }
                            Err(_) => {
                                ui.context_directory_draft = None;
                                ui.context_directory_refused = true;
                            }
                        }
                    },
                );
            });
        }
        row = row.child(browse.build_keyed(&kit, "settings-native-ai-browse-context"));
        if let Some(path) = &ui.context_directory_draft {
            row = row.child(rune::text(path.as_str()).key("settings-native-ai-context-draft"));
            if !ui.context_picker_pending && ui.context_status != Some(ContextOpenStatus::Pending) {
                row = row.child(
                    rune_kit::Button::new(t(if durable {
                        "settings.ai.contextSaveDurable"
                    } else {
                        "settings.ai.contextUseUntilClose"
                    }))
                    .on_press(move |s: &mut AppState| {
                        if !owns_model_settings(s)
                            || s.ai.native_ai_profiles.context_mount != Some(owner)
                            || s.ai.native_ai_profiles.context_picker_pending
                            || s.ai.native_ai_profiles.context_directory_draft.is_none()
                        {
                            return;
                        }
                        let approved = if durable {
                            s.desktop.save_ai_context_durable_directory(owner)
                        } else {
                            s.desktop.approve_ai_context_session_directory(owner)
                        };
                        let ui = &mut s.ai.native_ai_profiles;
                        ui.context_directory_refused = !approved;
                        if approved {
                            ui.context_directory_active = ui.context_directory_draft.take();
                        }
                    })
                    .build_keyed(
                        &kit,
                        if durable {
                            "settings-native-ai-save-context-durable"
                        } else {
                            "settings-native-ai-use-context-session"
                        },
                    ),
                );
            }
        }
        if durable {
            row = row.child(
                rune::text(t("settings.ai.contextDurableNote"))
                    .key("settings-native-ai-context-durable-note"),
            );
            if !ui.context_picker_pending && ui.context_status != Some(ContextOpenStatus::Pending) {
                row = row.child(
                    rune_kit::Button::new(t("settings.ai.contextForgetDurable"))
                        .on_press(move |s: &mut AppState| {
                            if !owns_model_settings(s)
                                || s.ai.native_ai_profiles.context_mount != Some(owner)
                                || s.ai.native_ai_profiles.context_picker_pending
                            {
                                return;
                            }
                            let forgotten = s.desktop.revoke_ai_context_durable_directory();
                            let ui = &mut s.ai.native_ai_profiles;
                            ui.context_directory_refused = !forgotten;
                            if forgotten {
                                ui.context_directory_active = None;
                            }
                        })
                        .build_keyed(&kit, "settings-native-ai-forget-context-durable"),
                );
            }
        }
        if let Some(active) = &ui.context_directory_active {
            row = row.child(rune::text(active.as_str()).key("settings-native-ai-context-active"));
        }
        if ui.context_directory_refused {
            row = row.child(
                rune::text(t(if durable {
                    "settings.ai.contextDurableRefused"
                } else {
                    "settings.ai.contextRefused"
                }))
                .key("settings-native-ai-context-pick-refused"),
            );
        }
    }
    rune::col().w_full().gap(12.).child(row).child(body)
}

fn dialog_slots(state: &AppState) -> ModelProfileDialogSlots<AppState> {
    let enabled = state.desktop.supports_local_model_actions();
    ModelProfileDialogSlots {
        open: |s| s.ai.native_ai_profiles.view.dialog_open,
        open_epoch: |s| s.ai.native_ai_profiles.open_epoch,
        profile: |s| s.ai.native_ai_profiles.view.editing_profile.as_ref(),
        dark: AppState::dark_theme,
        form: native_profile_slots! {
            ai.native_ai_profiles.draft;
            reset_catalog: |s: &mut AppState| s.ai.native_ai_profiles.retire_model_actions();
            open: |s| s.ai.native_ai_profiles.dropdown,
            set_open: |s, value| s.ai.native_ai_profiles.dropdown = value,
            validating: |s| {
                s.ai.native_ai_profiles.model_validating
                    && s.ai.native_ai_profiles.model_delivery.is_some()
            },
            config_error: |s| {
                if s.ai.native_ai_profiles.model_action_failed {
                    Some(t("settings.ai.localCatalogFailed").to_owned())
                } else {
                    s.ai.native_ai_profiles.error_label().map(str::to_owned)
                }
            },
            fetching_remote_models: |s| {
                !s.ai.native_ai_profiles.model_validating
                    && s.ai.native_ai_profiles.model_delivery.is_some()
            },
            remote_models: |s| &s.ai.native_ai_profiles.fetched_models,
            validate_ok: |s| s.ai.native_ai_profiles.catalog_reachable,
            on_fetch_models: if enabled && state.ai.native_ai_profiles.allows_local_models(false) {
                Some(|s| s.start_local_models(false))
            } else {
                None
            },
            on_model_change: |s, value| {
                s.ai.native_ai_profiles.model_delivery = None;
                s.ai.native_ai_profiles.catalog_reachable = false;
                s.ai.native_ai_profiles.model_action_failed = false;
                s.ai.native_ai_profiles.draft.model = TextEdit::new(value)
            },
            on_validate: if enabled && state.ai.native_ai_profiles.allows_local_models(true) {
                Some(|s| s.start_local_models(true))
            } else {
                None
            },
            on_cancel: |_| {},
            on_save: |_| {},
            on_cancel_high_risk: |_| {},
            on_confirm_high_risk: |_| {},
        },
    }
}

#[cfg(test)]
mod binding_tests {
    use super::*;

    #[test]
    fn model_catalog_admission_uses_current_owner_and_approved_endpoint() {
        use datazen_ui_api::AiProviderType;
        let mut state = AppState::default();
        let ui = &mut state.ai.native_ai_profiles;
        ui.draft.handle_provider_change(AiProviderType::Ollama, &[]);
        ui.draft.api_key = TextEdit::new(String::new());
        ui.draft.endpoint = TextEdit::new("http://127.0.0.1:11434/v1");
        ui.draft.model = TextEdit::new("qa-local:large");
        assert!(!ui.allows_local_models(false), "closed form has no authority");
        ui.view.begin_add_model();
        assert!(ui.allows_local_models(false));
        assert!(ui.allows_local_models(true));

        for invalid in [
            "",
            "http://localhost:11434/v1",
            "https://api.openai.com/v1",
            "https://example.invalid/127.0.0.1",
        ] {
            ui.draft.endpoint = TextEdit::new(invalid);
            assert!(!ui.allows_local_models(false), "{invalid:?}");
        }
        ui.draft.endpoint = TextEdit::new("http://127.0.0.1:11434/v1");
        ui.draft.api_key = TextEdit::new("synthetic-not-a-real-key");
        assert!(!ui.allows_local_models(false));
        assert!(!ui.allows_local_models(true));
        ui.draft.api_key = TextEdit::new(String::new());
        ui.draft.model = TextEdit::new(" invalid ");
        assert!(ui.allows_local_models(false));
        assert!(!ui.allows_local_models(true));

        ui.draft.handle_provider_change(AiProviderType::Custom, &[]);
        ui.draft.endpoint = TextEdit::new("https://example.invalid/v1");
        ui.draft.api_key = TextEdit::new("synthetic-not-a-real-key");
        assert!(!ui.allows_local_models(false));
        assert!(!ui.allows_local_models(true));
        assert!(ui.model_delivery.is_none(), "no automatic probe from draft edits");
    }

    #[test]
    fn retiring_catalog_owner_clears_real_status_and_pending_receipt() {
        let mut state = AppState::default();
        let ui = &mut state.ai.native_ai_profiles;
        let (tx, rx) = std::sync::mpsc::channel();
        ui.model_delivery = Some(rx);
        ui.catalog_reachable = true;
        ui.model_action_failed = true;
        ui.model_validating = true;
        ui.retire_model_actions();
        assert!(!ui.catalog_reachable);
        assert!(!ui.model_action_failed);
        assert!(!ui.model_validating);
        assert!(ui.model_delivery.is_none());
        assert!(ui.fetched_models.is_empty());
        assert!(tx.send(datazen_ui_api::native_ai_profiles::LocalModelReply::CatalogReachable).is_err());
    }

    #[test]
    fn safety_edits_keep_the_catalog_valid_until_the_protocol_changes() {
        let mut state = AppState::default();
        let form = dialog_slots(&state).form;
        state.ai.native_ai_profiles.catalog_reachable = true;
        let confirm = state
            .ai.native_ai_profiles
            .draft
            .safety_gate
            .require_sql_confirm;
        (form.on_gate_max_sample_rows)(&mut state, 7);
        (form.on_toggle_sql_confirm)(&mut state);
        let gate = &state.ai.native_ai_profiles.draft.safety_gate;
        assert_eq!(gate.max_sample_rows, 7);
        assert_eq!(gate.require_sql_confirm, !confirm);
        assert!(state.ai.native_ai_profiles.catalog_reachable);

        (form.on_protocol_change)(&mut state, "openai".into());
        assert_eq!(state.ai.native_ai_profiles.draft.custom_protocol, "openai");
        assert!(!state.ai.native_ai_profiles.catalog_reachable);
    }

    #[test]
    fn safety_sliders_reach_each_limit_and_follow_their_own_step() {
        use crate::views::ai::model_profile_form::ModelProfileForm;
        use rune::{Env, Key, KeyEvent, Runtime};

        let mut rt = Runtime::new(
            AppState::default(),
            |s: &AppState, _| {
                let mut layer = Vec::new();
                let form = ModelProfileForm::new(dialog_slots(s).form);
                rune::col()
                    .w_full()
                    .h_full()
                    .child(form.build(s, false, &mut layer))
                    .children(layer)
            },
            (960., 1400.),
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        rt.frame(0.);
        rt.frame(0.);
        let press = |rt: &mut Runtime<AppState>, suffix: &str| {
            let (x, y) = rt
                .find(&format!("ai-profile-form-{suffix}"))
                .unwrap_or_else(|| panic!("missing {suffix}"));
            rt.pointer_move(x, y);
            rt.frame(0.02);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.02);
            rt.frame(0.02);
        };
        press(&mut rt, "tab-safety");
        press(&mut rt, "preset-enterprise_balanced");
        for (suffix, min, step, max) in [
            ("max-sample-rows", 1, 1, 10),
            ("max-tool-rounds", 1, 1, 50),
            ("api-retries", 0, 1, 10),
            ("max-tool-tokens", 1000, 1000, 200000),
            ("max-tool-result-bytes", 256, 256, 65536),
            ("max-tool-duration-secs", 10, 10, 1800),
        ] {
            press(&mut rt, suffix);
            for (key, value) in [(Key::Home, min), (Key::Right, min + step), (Key::End, max)] {
                rt.key(KeyEvent {
                    key,
                    mods: Default::default(),
                });
                rt.frame(0.02);
                let name = format!("ai-profile-form-{suffix}-value");
                let expected = value.to_string();
                let info = rt
                    .elements()
                    .into_iter()
                    .find(|item| !item.exiting && item.key.as_deref() == Some(name.as_str()))
                    .unwrap_or_else(|| panic!("missing {name}"));
                assert_eq!(info.text.as_deref(), Some(expected.as_str()), "{suffix}");
            }
        }
    }
}
