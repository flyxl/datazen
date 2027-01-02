
#![allow(dead_code)]

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{tok, TextEdit};
use rune_kit::{IconButton, IconButtonVariant};

use crate::hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm};
use crate::icons::{ICON_FOLDER_OPEN, ICON_PLUS, ICON_SPARKLES};
use crate::ui::confirm_dialog::ConfirmKind;
use crate::ui::tooltip::Tooltip;
use crate::views::settings::ai::model_profile_list_item::ModelProfileListItem;
use crate::views::settings::settings_ui::{toggle_row, ToggleRow as ToggleRowSpec};
use datazen_ui_api::{AiModelProfile, AiSettingsConfig};

pub const CONTEXT_DIR_SAVED_WINDOW: f64 = 2.0;


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EgressToggle {
    NeedsConfirm(u64),
    Apply(bool),
}

#[derive(Clone, Default)]
pub struct AiSettingsSectionState {
    pub context_dir_draft: TextEdit,
    pub resynced_context_dir: String,
    pub default_context_dir: Option<String>,
    pub context_dir_saved_until: Option<f64>,
    pub dialog_open: bool,
    pub editing_profile: Option<AiModelProfile>,
    pub egress_confirm: ConfirmDialogState,
}

impl AiSettingsSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn resync_context_dir(&mut self, persisted: &str) {
        if self.resynced_context_dir != persisted {
            self.resynced_context_dir = persisted.to_owned();
            self.context_dir_draft = TextEdit::new(persisted.to_owned());
        }
    }

    pub fn reset_context_dir_draft(&mut self, persisted: &str) {
        self.resynced_context_dir = persisted.to_owned();
        self.context_dir_draft = TextEdit::new(persisted.to_owned());
    }

    pub fn note_default_context_dir(&mut self, dir: Option<String>) {
        self.default_context_dir = dir;
    }

    pub fn begin_save_context_dir(&mut self, now: f64) -> String {
        self.context_dir_saved_until = Some(now + CONTEXT_DIR_SAVED_WINDOW);
        self.context_dir_draft.text.clone()
    }

    pub fn context_dir_saved(&self, now: f64) -> bool {
        self.context_dir_saved_until
            .is_some_and(|until| now < until)
    }

    pub fn begin_add_model(&mut self) {
        self.editing_profile = None;
        self.dialog_open = true;
    }

    pub fn begin_edit_model(&mut self, profile: AiModelProfile) {
        self.editing_profile = Some(profile);
        self.dialog_open = true;
    }

    pub fn close_model_dialog(&mut self) {
        self.dialog_open = false;
    }

    pub fn toggle_strict_egress(&mut self, enabled: bool, current: Option<bool>) -> EgressToggle {
        self.toggle_strict_egress_with_copy(
            enabled,
            current,
            t("settings.ai.strictEgressDisableTitle"),
            t("settings.ai.strictEgressDisableMessage"),
        )
    }

    pub fn toggle_strict_egress_with_copy(
        &mut self,
        enabled: bool,
        current: Option<bool>,
        title: &str,
        message: &str,
    ) -> EgressToggle {
        if !enabled && current == Some(true) {
            let id = self.egress_confirm.open(ConfirmOptionsVm {
                title: title.to_owned(),
                message: message.to_owned(),
                kind: ConfirmKind::Warning,
                ..ConfirmOptionsVm::default()
            });
            EgressToggle::NeedsConfirm(id)
        } else {
            EgressToggle::Apply(enabled)
        }
    }

    pub fn resolve_egress_confirm(&mut self, result: bool) -> bool {
        matches!(self.egress_confirm.answer_pending(result), Some(true))
    }
}


pub struct AiSettingsSection<'a, S: 'static> {
    key: &'a str,
    state: &'a AiSettingsSectionState,
    settings_config: Option<&'a AiSettingsConfig>,
    is_configured: bool,
    config_error: Option<&'a str>,
    strict_egress: Option<bool>,
    show_global_egress: bool,
    context_dir_saved: bool,
    models_only: bool,
    context_settings: Option<El>,
    skills_section: Option<El>,
    memory_section: Option<El>,
    tool_bridge_section: Option<El>,
    model_dialog: Option<Rc<dyn Fn(&S, bool, &mut Vec<El>)>>,
    context_dir_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AiSettingsSection<'_, S> {
        on_save_context_dir(&mut S, &mut Tx);
        on_browse_context_dir(&mut S, &mut Tx);
        on_open_context_dir(&mut S);
        on_add_model(&mut S);
        on_edit_model(&mut S, AiModelProfile);
        on_duplicate_model(&mut S, String);
        on_set_default(&mut S, String);
        on_delete_model(&mut S, String);
        on_toggle_strict_egress(&mut S, bool, String, String);
        on_egress_confirm_resolved(&mut S, bool);
    }
}

impl<'a, S: 'static> AiSettingsSection<'a, S> {
    pub fn new(key: &'a str, state: &'a AiSettingsSectionState) -> Self {
        Self {
            key,
            state,
            settings_config: None,
            is_configured: false,
            config_error: None,
            strict_egress: None,
            show_global_egress: false,
            context_dir_saved: false,
            models_only: false,
            context_settings: None,
            skills_section: None,
            memory_section: None,
            tool_bridge_section: None,
            model_dialog: None,
            context_dir_edit: None,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub settings_config: Option<&'a AiSettingsConfig>;
        pub is_configured: bool;
        pub config_error: Option<&'a str>;
        pub context_dir_saved: bool;
        pub context_settings: Option<El>;
        pub skills_section: Option<El>;
        pub memory_section: Option<El>;
        pub tool_bridge_section: Option<El>;
    }

    pub(crate) fn models_only(mut self) -> Self {
        self.models_only = true;
        self
    }

    pub fn strict_egress(mut self, value: Option<bool>) -> Self {
        self.strict_egress = value;
        self.show_global_egress = true;
        self
    }

    pub fn model_dialog(mut self, build: impl Fn(&S, bool, &mut Vec<El>) + 'static) -> Self {
        self.model_dialog = Some(Rc::new(build));
        self
    }

    pub fn context_dir_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.context_dir_edit = Some(Rc::new(f));
        self
    }

    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let key = self.key;
        let state = self.state;

        let profiles: &[AiModelProfile] = self
            .settings_config
            .map(|c| c.profiles.as_slice())
            .unwrap_or(&[]);
        let active_profile_id = self
            .settings_config
            .map(|c| c.active_profile_id.as_str())
            .unwrap_or("");

        let mut section = layout::stack(key.to_owned(), 24.0);

        if !self.models_only {
            section = section.child(section_title(
                &k,
                layer,
                format!("{key}-dir-title"),
                t("context.openDir"),
                "",
            ));

            let mut dir_row = layout::aligned_row(format!("{key}-dir"), 8.0);
            let mut field = crate::ui::path_input::path_field(
                format!("{key}-dir-input"),
                &state.context_dir_draft,
                40.0,
                dark,
                false,
            );
            if let Some(edit) = &self.context_dir_edit {
                let edit = edit.clone();
                field = field.on_edit(move |s: &mut S| edit(s));
            }
            let placeholder = state
                .default_context_dir
                .clone()
                .unwrap_or_else(|| t("context.dirSettingDesc").to_owned());
            field = field.placeholder(placeholder);
            let mut path_input = layout::control_group(format!("{key}-dir-path-input"), 4.0)
                .flex_width()
                .child(field.build(dark));
            if let Some(on_browse) = &self.callbacks.on_browse_context_dir {
                let on_browse = Rc::clone(on_browse);
                path_input = path_input.child(
                    IconButton::new(&ICON_FOLDER_OPEN)
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::ExtraLarge)
                        .label(t("common.browse"))
                        .on_press(move |s: &mut S, tx: &mut rune::Tx| on_browse(s, tx))
                        .build_keyed(&k, format!("{key}-dir-browse")),
                );
            }
            dir_row = dir_row.child(path_input);

            let save_label = if self.context_dir_saved {
                t("common.success")
            } else {
                t("common.save")
            };
            let mut save_button = Button::new(save_label)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::ExtraLarge);
            if let Some(on_save) = &self.callbacks.on_save_context_dir {
                let on_save = Rc::clone(on_save);
                save_button = save_button.on_press(move |s: &mut S, tx: &mut Tx| on_save(s, tx));
            }
            dir_row = dir_row.child(save_button.build_keyed(&k, format!("{key}-dir-save")));

            let mut open_button = IconButton::new(&ICON_FOLDER_OPEN)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .label(t("context.openDir"));
            open_button = open_button.on_optional_press(&self.callbacks.on_open_context_dir);
            dir_row = dir_row.child(open_button.build_keyed(&k, format!("{key}-dir-open")));
            section = section.child(dir_row);
        }

        if self.settings_config.is_some() {
            section.extend_children(self.context_settings);
            section.extend_children(self.skills_section);
            section.extend_children(self.memory_section);
        }
        section.extend_children(self.tool_bridge_section);

        let header_title = section_title(
            &k,
            layer,
            format!("{key}-models-title"),
            t("settings.ai.modelsTitle"),
            t("settings.ai.description"),
        );
        let badge = k
            .muted_text(
                if self.is_configured {
                    t("settings.ai.configured")
                } else {
                    t("settings.ai.notConfigured")
                }
                .to_owned(),
                tok::type_::LABEL,
            )
            .key(format!("{key}-configured"));
        let add_button = Button::new(t("settings.ai.addModel"))
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Large)
            .icon(&ICON_PLUS)
            .on_optional_press(&self.callbacks.on_add_model);
        section = section.child(
            layout::aligned_row(format!("{key}-models-header"), 12.0)
                .pb(13.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base.alpha(0.6))
                .child(header_title.w(0.0).flex_width())
                .child(badge)
                .child(add_button.build_keyed(&k, "add-ai-model-button")),
        );

        section.push_some(self.config_error, |error| {
            k.error_text(error.to_owned(), tok::type_::LABEL)
                .selectable(true)
                .key(format!("{key}-error"))
        });

        if profiles.is_empty() {
            let empty_add = Button::new(t("settings.ai.addModel"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .icon(&ICON_PLUS)
                .on_optional_press(&self.callbacks.on_add_model);
            section = section.child(
                layout::stack("ai-models-empty", 12.0)
                    .center()
                    .px(32.0)
                    .py(33.0)
                    .outlined(k, 12.0)
                    .fill(k.c.surface_base.alpha(0.5))
                    .child(icon(&ICON_SPARKLES, 32.0).color(k.c.text_muted))
                    .child(k.muted_text(
                        t("settings.ai.noModels").to_owned(),
                        crate::ui::typography::BODY,
                    ))
                    .child(row().center().pt(4.0).child(empty_add.build(&k))),
            );
        } else {
            let mut list = layout::full_column("ai-models-list");
            for profile in profiles {
                let mut item = ModelProfileListItem::<S>::new(profile)
                    .is_default(profile.is_default == Some(true) || profile.id == active_profile_id)
                    .is_active(profile.id == active_profile_id);
                if let Some(on_set_default) = &self.callbacks.on_set_default {
                    let on_set_default = Rc::clone(on_set_default);
                    let id = profile.id.clone();
                    item = item.on_set_default(move |s: &mut S| on_set_default(s, id.clone()));
                }
                if let Some(on_edit) = &self.callbacks.on_edit_model {
                    let on_edit = Rc::clone(on_edit);
                    let owned = profile.clone();
                    item = item.on_edit(move |s: &mut S| on_edit(s, owned.clone()));
                }
                if let Some(on_duplicate) = &self.callbacks.on_duplicate_model {
                    let on_duplicate = Rc::clone(on_duplicate);
                    let id = profile.id.clone();
                    item = item.on_duplicate(move |s: &mut S| on_duplicate(s, id.clone()));
                }
                if let Some(on_delete) = &self.callbacks.on_delete_model {
                    let on_delete = Rc::clone(on_delete);
                    let id = profile.id.clone();
                    item = item.on_delete(move |s: &mut S| on_delete(s, id.clone()));
                }
                list = list.child(item.build(dark));
            }
            section = section.child(list);
        }

        if !self.models_only || self.show_global_egress {
            let checked = self.strict_egress != Some(false);
            let on_toggle = self
                .callbacks
                .on_toggle_strict_egress
                .as_ref()
                .map(Rc::clone);
            let title = t("settings.ai.strictEgressDisableTitle").to_owned();
            let message = t("settings.ai.strictEgressDisableMessage").to_owned();
            let egress = toggle_row::<S>(
                &k,
                layer,
                ToggleRowSpec::new(
                    format!("{key}-egress"),
                    t("settings.ai.strictEgress"),
                    checked,
                )
                .hint(t("settings.ai.strictEgressHint")),
                Rc::new(move |state, next| {
                    if let Some(on_toggle) = &on_toggle {
                        on_toggle(state, next, title.clone(), message.clone());
                    }
                }),
            );
            section = section.child(
                layout::full_column(format!("{key}-egress-section"))
                    .pt(16.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base.alpha(0.6))
                    .child(egress),
            );
        }

        if state.dialog_open {
            if let Some(build_dialog) = &self.model_dialog {
                build_dialog(s, dark, layer);
            }
        }

        let mut confirm_host =
            ConfirmDialogHost::<S>::new(&state.egress_confirm).settings_warning_style();
        if let Some(on_resolved) = &self.callbacks.on_egress_confirm_resolved {
            let on_resolved = Rc::clone(on_resolved);
            confirm_host = confirm_host.on_resolved(move |s: &mut S, result: bool| {
                on_resolved(s, result);
            });
        }
        confirm_host.build(dark, layer);

        section
    }
}

pub fn section_title(k: &Kit, layer: &mut Vec<El>, key: String, title: &str, hint: &str) -> El {
    let mut heading = layout::full_row(key.clone())
        .min_h(20.0)
        .gap(4.0)
        .center_y()
        .child(k.muted_text(title.to_owned(), tok::type_::TITLE));
    if !hint.is_empty() {
        let mark = row()
            .key(format!("{key}-mark"))
            .size(16.0, 16.0)
            .center()
            .outlined(k, 8.0)
            .child(k.muted_text("?".to_owned(), tok::type_::LABEL));
        heading = heading.child(
            Tooltip::new(format!("{key}-hint"))
                .trigger(mark)
                .text(hint.to_owned())
                .build(k, layer),
        );
    }
    heading
}
