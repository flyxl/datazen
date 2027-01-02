

use crate::ui::prelude::*;
use datazen_ui_api::{AiModelProfile, ProviderListItem};

use crate::ui::dialog::Dialog;
use crate::views::settings::ai::model_profile_form::{ModelProfileForm, ModelProfileFormSlots};
use crate::views::settings::ai::use_model_profile_draft::{ModelProfileDraft, SaveRequest};

pub trait ModelProfileDialogHost {
    fn model_profile_dialog_draft(&mut self) -> &mut ModelProfileDraft;
    fn model_profile_dialog_providers(&self) -> Vec<ProviderListItem>;
    fn save_model_profile(&mut self, profile: AiModelProfile) -> bool;
    fn close_model_profile_dialog(&mut self);
}

fn perform_saved_payload<S: ModelProfileDialogHost>(s: &mut S, payload: AiModelProfile) {
    s.model_profile_dialog_draft().begin_save();
    let success = s.save_model_profile(payload);
    s.model_profile_dialog_draft().end_save();
    if success {
        s.close_model_profile_dialog();
    }
}

fn perform_save<S: ModelProfileDialogHost>(s: &mut S) {
    let providers = s.model_profile_dialog_providers();
    match s.model_profile_dialog_draft().request_save(&providers) {
        SaveRequest::ConfirmHighRisk => {}
        SaveRequest::Save(payload) => perform_saved_payload(s, payload),
    }
}

fn confirm_high_risk<S: ModelProfileDialogHost>(s: &mut S) {
    let providers = s.model_profile_dialog_providers();
    if let SaveRequest::Save(payload) = s.model_profile_dialog_draft().confirm_high_risk(&providers)
    {
        perform_saved_payload(s, payload);
    }
}

pub struct ModelProfileDialogSlots<S: 'static> {
    pub open: fn(&S) -> bool,
    pub open_epoch: fn(&S) -> u64,
    pub profile: fn(&S) -> Option<&AiModelProfile>,
    pub dark: fn(&S) -> bool,
    pub form: ModelProfileFormSlots<S>,
}

impl<S: 'static> Clone for ModelProfileDialogSlots<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S: 'static> Copy for ModelProfileDialogSlots<S> {}

pub struct ModelProfileDialog<S: ModelProfileDialogHost + 'static> {
    slots: ModelProfileDialogSlots<S>,
    on_catalog_draft_edit: Option<fn(&mut S)>,
}

impl<S: ModelProfileDialogHost + 'static> ModelProfileDialog<S> {
    pub fn new(slots: ModelProfileDialogSlots<S>) -> Self {
        Self {
            slots,
            on_catalog_draft_edit: None,
        }
    }

    pub(crate) fn catalog_connection_test(mut self, on_draft_edit: fn(&mut S)) -> Self {
        self.on_catalog_draft_edit = Some(on_draft_edit);
        self
    }

    pub fn build(&self, s: &S, layer: &mut Vec<El>) {
        if !(self.slots.open)(s) {
            return;
        }
        let dark = (self.slots.dark)(s);
        let k = kit(dark);
        let title = if (self.slots.profile)(s).is_some() {
            t("settings.ai.editModel")
        } else {
            t("settings.ai.addModel")
        };

        let mut form_slots = self.slots.form;
        form_slots.on_cancel = |s: &mut S| s.close_model_profile_dialog();
        form_slots.on_save = perform_save::<S>;
        form_slots.on_confirm_high_risk = confirm_high_risk::<S>;
        form_slots.on_cancel_high_risk =
            |s: &mut S| s.model_profile_dialog_draft().show_high_risk_modal = false;

        let mut form = ModelProfileForm::new(form_slots);
        form.catalog_connection_labels = self.on_catalog_draft_edit.is_some();
        form.on_catalog_draft_edit = self.on_catalog_draft_edit;
        let mut scratch = Vec::new();
        let body = form.build(s, dark, &mut scratch);

        let dialog = Dialog::new("model-profile-dialog", title)
            .open_at((self.slots.open_epoch)(s))
            .width(576.0)
            .fit()
            .body_max_height(448.0)
            .child(body)
            .on_close(|s: &mut S| s.close_model_profile_dialog());
        dialog.build(&k, layer);
        layer.extend(scratch);
    }
}
