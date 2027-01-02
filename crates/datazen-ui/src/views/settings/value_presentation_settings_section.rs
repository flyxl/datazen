
mod view;
pub use view::ValuePresentationSettingsSection;
#[cfg(test)]
mod tests;
use rune::TextEdit;
use std::rc::Rc;

use crate::i18n::t;
use crate::support::value_presentation::contracts::{
    problems_summary, ConfigValidationResult, PresentationEnvironment,
    ValuePresentationContribution,
};
use crate::support::value_presentation::settings::StoredValuePresentationSettings;
use crate::support::value_presentation::temporal_math::is_valid_time_zone_name;
use crate::support::value_presentation::timestamp_config::{
    validate_timestamp_options, FormatSerde, TimestampOptions, TimestampOptionsValidation,
};

use crate::support::value_presentation::timestamp_format::{
    is_valid_iana_time_zone_name, TimeZoneSpec,
};
use crate::support::value_presentation::value_presentation_rules::{
    describe_rule_match, validate_value_presentation_rule, ValuePresentationRule,
    ValuePresentationRuleValidation, MAX_PATTERN_LENGTH, MAX_VALUE_PRESENTATION_RULES,
};
use crate::views::settings::value_presentation_rule_editor::{
    InterpretationChoice, TimeZoneKindChoice, ValuePresentationRuleEditorState,
};
use crate::views::settings::value_presentation_section_helpers::{
    build_preview_options, compute_timestamp_preview, draft_from_stored, TimestampDisplayDraft,
    TimestampPreviewResult,
};
use datazen_ui_api::{NativeTimestampRendererUpdate, NativeValuePresentationUpdate};

crate::ui::select::select_slot! {
    pub enum SectionSelect {
        Format,
        TimeZone,
        PreviewSource,
    }
    on ValuePresentationSettingsSectionState;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditingRule {
    New,
    Index(usize),
}

#[derive(Clone)]
struct AppliedSnapshot(Rc<StoredValuePresentationSettings>);

impl PartialEq for AppliedSnapshot {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
            || super::value_presentation_section_helpers::same_stored_snapshot(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq)]
pub struct ValuePresentationSettingsSectionState {
    pub stored: Rc<StoredValuePresentationSettings>,
    applied_stored: AppliedSnapshot,
    pub draft: TimestampDisplayDraft,
    pub iana_name: TextEdit,
    pub external_update: bool,
    pub error: Option<String>,
    pub saved: bool,
    pub saving: bool,
    pub preview_interpretation: InterpretationChoice,
    pub rules_open: bool,
    pub rule_drafts: Vec<ValuePresentationRule>,
    pub editing_rule: Option<EditingRule>,
    pub editor: ValuePresentationRuleEditorState,
    pub open_select: Option<SectionSelect>,
}

fn iana_text_of(draft: &TimestampDisplayDraft) -> String {
    match &draft.options.display_time_zone {
        TimeZoneSpec::Iana { name } => name.clone(),
        _ => String::new(),
    }
}

impl ValuePresentationSettingsSectionState {
    pub fn new(stored: Rc<StoredValuePresentationSettings>) -> Self {
        let draft = draft_from_stored(&stored);
        let iana = iana_text_of(&draft);
        let rule_drafts = stored.rules.clone().unwrap_or_default();
        Self {
            stored: Rc::clone(&stored),
            applied_stored: AppliedSnapshot(stored),
            draft,
            iana_name: TextEdit::new(iana),
            external_update: false,
            error: None,
            saved: false,
            saving: false,
            preview_interpretation: InterpretationChoice::Native,
            rules_open: false,
            rule_drafts,
            editing_rule: None,
            editor: ValuePresentationRuleEditorState::default(),
            open_select: None,
        }
    }

    pub fn note_stored(&mut self, stored: Rc<StoredValuePresentationSettings>) {
        self.stored = Rc::clone(&stored);
        let incoming = AppliedSnapshot(Rc::clone(&stored));
        if incoming == self.applied_stored {
            self.applied_stored = incoming;
            return;
        }
        let new_draft = draft_from_stored(&stored);
        let new_rules = stored.rules.as_deref().unwrap_or_default();
        let applied_draft = draft_from_stored(&self.applied_stored.0);
        let applied_rules = self.applied_stored.0.rules.as_deref().unwrap_or_default();
        let options = self.options_to_save();
        let format_unsaved = (self.draft.enabled != applied_draft.enabled
            || options != applied_draft.options)
            && (self.draft.enabled != new_draft.enabled || options != new_draft.options);
        let rules_unsaved = self.rule_drafts.as_slice() != applied_rules
            && self.rule_drafts.as_slice() != new_rules;
        if format_unsaved || rules_unsaved {
            self.external_update = true;
            return;
        }
        self.rule_drafts = new_rules.to_vec();
        self.applied_stored = incoming;
        self.external_update = false;
        self.draft = new_draft;
        self.iana_name.text = iana_text_of(&self.draft);
        self.editing_rule = None;
        self.error = None;
        self.saved = false;
    }

    pub fn options_to_save(&self) -> TimestampOptions {
        let mut options = self.draft.options.clone();
        if matches!(options.display_time_zone, TimeZoneSpec::Iana { .. }) {
            options.display_time_zone = TimeZoneSpec::Iana {
                name: self.iana_name.text.trim().to_owned(),
            };
        }
        options
    }

    fn iana_trimmed(&self) -> &str {
        self.iana_name.text.trim()
    }

    pub fn iana_format_invalid(&self) -> bool {
        let name = self.iana_trimmed();
        matches!(
            self.draft.options.display_time_zone,
            TimeZoneSpec::Iana { .. }
        ) && !name.is_empty()
            && !is_valid_iana_time_zone_name(name)
    }

    pub fn iana_unknown(&self) -> bool {
        let name = self.iana_trimmed();
        matches!(
            self.draft.options.display_time_zone,
            TimeZoneSpec::Iana { .. }
        ) && !name.is_empty()
            && is_valid_iana_time_zone_name(name)
            && !is_valid_time_zone_name(name)
    }

    fn saved_draft(&self) -> TimestampDisplayDraft {
        draft_from_stored(&self.stored)
    }

    pub fn is_dirty(&self) -> bool {
        let saved = self.saved_draft();
        self.draft.enabled != saved.enabled
            || self.options_to_save() != saved.options
            || self.rule_drafts.as_slice() != self.stored.rules.as_deref().unwrap_or_default()
    }


    pub fn set_enabled(&mut self, enabled: bool) {
        self.draft.enabled = enabled;
        self.saved = false;
    }

    pub fn set_format(&mut self, format: FormatSerde) {
        self.draft.options.format = format;
        self.saved = false;
    }

    pub fn set_time_zone_kind(&mut self, kind: TimeZoneKindChoice) {
        self.draft.options.display_time_zone = match kind {
            TimeZoneKindChoice::Iana => TimeZoneSpec::Iana {
                name: self.iana_trimmed().to_owned(),
            },
            TimeZoneKindChoice::Local => TimeZoneSpec::Local,
            TimeZoneKindChoice::Utc => TimeZoneSpec::Utc,
        };
        self.saved = false;
    }

    pub fn iana_edit_landed(&mut self) {
        self.saved = false;
    }

    pub fn set_preview_interpretation(&mut self, interpretation: InterpretationChoice) {
        self.preview_interpretation = interpretation;
    }

    pub fn toggle_rules_open(&mut self) {
        self.rules_open = !self.rules_open;
    }


    pub fn set_editing_rule(&mut self, editing: Option<EditingRule>) {
        if let Some(EditingRule::Index(index)) = editing {
            let initial = self.rule_drafts.get(index);
            self.editor = ValuePresentationRuleEditorState::new(initial);
        } else {
            self.editor = ValuePresentationRuleEditorState::new(None);
        }
        self.editing_rule = editing;
    }

    pub fn save_rule_draft(&mut self, rule: ValuePresentationRule) {
        match self.editing_rule {
            Some(EditingRule::New) => self.rule_drafts.push(rule),
            Some(EditingRule::Index(index)) => {
                if let Some(entry) = self.rule_drafts.get_mut(index) {
                    *entry = rule;
                }
            }
            None => {}
        }
        self.editing_rule = None;
        self.saved = false;
    }

    pub fn delete_rule(&mut self, index: usize) {
        if index < self.rule_drafts.len() {
            self.rule_drafts.remove(index);
        }
    }

    pub fn toggle_rule_enabled(&mut self, index: usize) {
        if let Some(rule) = self.rule_drafts.get_mut(index) {
            rule.enabled = !rule.enabled;
        }
    }

    fn rule_destination(&self, index: usize, direction: i8) -> Option<usize> {
        self.rule_drafts.get(index)?;
        let next = index.checked_add_signed(isize::from(direction))?;
        (next < self.rule_drafts.len()).then_some(next)
    }

    pub fn move_rule(&mut self, index: usize, direction: i8) {
        if let Some(next) = self.rule_destination(index, direction) {
            self.rule_drafts.swap(index, next);
            self.saved = false;
        }
    }

    fn apply_rule_action(
        &mut self,
        index: usize,
        expected: &ValuePresentationRule,
        action: fn(&mut Self, usize),
    ) {
        if self.editing_rule.is_none() && self.rule_drafts.get(index) == Some(expected) {
            action(self, index);
        }
    }

    pub fn rules_add_gate(&self) -> bool {
        self.editing_rule.is_none() && self.rule_drafts.len() < MAX_VALUE_PRESENTATION_RULES
    }

    pub fn editing_other_names(&self) -> Vec<String> {
        self.rule_drafts
            .iter()
            .enumerate()
            .filter(|(index, _)| match self.editing_rule {
                Some(EditingRule::Index(editing)) => *index != editing,
                _ => true,
            })
            .map(|(_, rule)| rule.name.clone())
            .collect()
    }


    fn validate_draft_for_save(
        &mut self,
        contribution: Option<&Rc<dyn ValuePresentationContribution>>,
    ) -> Option<(TimestampOptions, serde_json::Value)> {
        if matches!(
            self.draft.options.display_time_zone,
            TimeZoneSpec::Iana { .. }
        ) {
            let name = self.iana_trimmed().to_owned();
            if name.is_empty() || !is_valid_iana_time_zone_name(&name) {
                self.error = Some(t("settings.valuePresentation.ianaInvalid").to_owned());
                return None;
            }
            if !is_valid_time_zone_name(&name) {
                self.error = Some(t("settings.valuePresentation.ianaUnknown").to_owned());
                return None;
            }
        }
        let options = self.options_to_save();
        let options_value =
            serde_json::to_value(&options).unwrap_or_else(|_| serde_json::Value::Null);
        if let TimestampOptionsValidation::Err(problems) =
            validate_timestamp_options(&options_value)
        {
            self.error = Some(format!(
                "{}: {}",
                t("settings.valuePresentation.invalidConfig"),
                problems_summary(&problems)
            ));
            return None;
        }
        if let Some(contribution) = contribution {
            if let ConfigValidationResult::Err(problems) =
                contribution.validate_config(&options_value)
            {
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.invalidConfig"),
                    problems_summary(&problems)
                ));
                return None;
            }
        }
        Some((options, options_value))
    }

    pub fn begin_save(
        &mut self,
        contribution: Option<&Rc<dyn ValuePresentationContribution>>,
    ) -> Option<NativeValuePresentationUpdate> {
        let (options, options_value) = self.validate_draft_for_save(contribution)?;
        let applied_draft = draft_from_stored(&self.applied_stored.0);
        let applied_rules = self.applied_stored.0.rules.as_deref().unwrap_or_default();
        let format_dirty =
            self.draft.enabled != applied_draft.enabled || options != applied_draft.options;
        let rules_dirty = self.rule_drafts.as_slice() != applied_rules;
        let mut rules = rules_dirty.then(|| Vec::with_capacity(self.rule_drafts.len()));
        for rule in &self.rule_drafts {
            let rule_value = serde_json::to_value(rule).unwrap_or_else(|_| serde_json::Value::Null);
            if let ValuePresentationRuleValidation::Err(problems) =
                validate_value_presentation_rule(&rule_value)
            {
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.invalidConfig"),
                    problems_summary(&problems)
                ));
                return None;
            }
            if let Some(values) = &mut rules {
                values.push(rule_value);
            }
        }
        self.saving = true;
        self.error = None;
        Some(NativeValuePresentationUpdate {
            timestamp_renderer: format_dirty.then_some(NativeTimestampRendererUpdate {
                enabled: self.draft.enabled,
                options: options_value,
            }),
            rules,
            column_override: None,
        })
    }

    pub fn note_save_ok(&mut self) {
        self.saving = false;
        self.saved = true;
        self.external_update = false;
    }

    pub fn note_save_error(&mut self) {
        self.saving = false;
        self.saved = false;
        self.error = Some(t("settings.valuePresentation.saveFailed").to_owned());
    }

    pub fn reset_to_stored(&mut self) {
        let next = draft_from_stored(&self.stored);
        self.iana_name.text = iana_text_of(&next);
        self.draft = next;
        self.rule_drafts = self.stored.rules.clone().unwrap_or_default();
        self.editing_rule = None;
        self.error = None;
        self.saved = false;
        self.external_update = false;
    }

    pub fn preview(
        &self,
        contribution: Option<Rc<dyn ValuePresentationContribution>>,
        environment: PresentationEnvironment<'_>,
    ) -> TimestampPreviewResult {
        compute_timestamp_preview(
            contribution.as_ref(),
            &build_preview_options(&self.options_to_save(), self.preview_interpretation),
            self.preview_interpretation,
            environment,
        )
    }

    pub fn shows_saved(&self) -> bool {
        self.saved && !self.is_dirty()
    }
}

impl std::fmt::Debug for ValuePresentationSettingsSectionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValuePresentationSettingsSectionState")
            .field("draft", &self.draft)
            .field("external_update", &self.external_update)
            .field("error", &self.error)
            .field("saved", &self.saved)
            .field("saving", &self.saving)
            .field("preview_interpretation", &self.preview_interpretation)
            .field("rules_open", &self.rules_open)
            .field("rule_drafts", &self.rule_drafts)
            .field("editing_rule", &self.editing_rule)
            .field("open_select", &self.open_select)
            .finish_non_exhaustive()
    }
}
