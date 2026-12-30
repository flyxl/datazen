//! Port of
//! `packages/frontend/src/windows/settings/ValuePresentationSettingsSection.tsx`
//! (T474, split with `value_presentation_section_helpers.rs`) —
//! Settings → Table data → time display (issue-32 T07, PRD
//! §3.1/§3.3, design §4/§5/§6). Mounted at the tail of the
//! TableDataSettingsSection, riding the data-browsing settings
//! page.
//!
//! ## What maps where
//!
//! - Draft + explicit save: the controls only edit the local draft
//!   ([`ValuePresentationSettingsSectionState`]); the Save button
//!   walks the normal save rail (`begin_save` → the host's
//!   `on_save` slot → `note_save_ok` / `note_save_error`). An
//!   illegal configuration (the validator, an invalid IANA name)
//!   is intercepted before the save with the reason in place; a
//!   failed save keeps the old configuration live (the draft
//!   survives, never shown as saved).
//! - The global default only governs native time values: the
//!   draft's interpretation stays native (the save never writes
//!   unix/text); the preview's time-source choice is preview-only.
//! - The preview runs the same road as the runtime (the helpers'
//!   [`compute_timestamp_preview`](crate::views::settings::
//!   value_presentation_section_helpers::compute_timestamp_preview));
//!   a missing contribution only degrades the preview (the
//!   configuration stays savable).
//! - The editable rule list (T08): new / edit / delete / enable /
//!   reorder inside the collapsible list; the rule drafts save
//!   with the panel draft (the one save rail). The editor itself
//!   is T469's, mounted inline over [`Self::editor`].
//! - T11 cross-window sync: the save is updater-shaped — only the
//!   paths the user actually changed (the format/switch, the rule
//!   list) enter the write; everything else comes from the fresh
//!   authoritative read ([`SavePlan`]'s two dirty flags). An
//!   external save while edits are pending only prompts
//!   ([`Self::note_stored`]'s per-path unsaved ruling); the
//!   "reload saved settings" button ([`Self::reset_to_stored`])
//!   is what overwrites the draft.
//!
//! ## Keys
//!
//! The React `data-testid`s stay verbatim (`value-presentation-
//! settings`, `-external-update`, `-reload-saved`,
//! `-contribution-missing`, `-enable`, `-format`, `-timezone`,
//! `-iana-name`, `-iana-error`, `-preview-source`, `-preview`,
//! `-preview-unix-badge`, `-preview-result`, `-rules-toggle`,
//! `-rules-empty`, `-rules-list`, `-rule-{i}`, the per-rule
//! `-edit/-delete/-up/-down/-toggle-{i}` actions, `-rule-add`,
//! `-error`, `-save`, `-reset`, `-saved`).
//!
//! Known deltas: the `border-t` divider is a 1pt filled rule (the
//! kit border is four-sided); the rule list's small link-styled
//! `<button>`s are ghost kit buttons; the rules toggle's chevron
//! folds into its label.

// Production consumer: Native Data Browsing wires this migrated section to
// the host's path-scoped settings persistence adapter.
mod view;
pub use view::ValuePresentationSettingsSection;
#[cfg(test)]
mod tests;
use rune::TextEdit;
use std::rc::Rc;

use crate::i18n::t;
use crate::support::value_presentation::contracts::{
    ConfigValidationResult, PresentationEnvironment, ValuePresentationContribution,
};
use crate::support::value_presentation::settings::{
    parse_stored_value_presentation_settings, StoredValuePresentationSettings,
};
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
use crate::support::value_presentation::value_presentation_save::{
    with_timestamp_renderer, with_value_presentation_rules,
};
use crate::views::settings::value_presentation_rule_editor::{
    InterpretationChoice, TimeZoneKindChoice, ValuePresentationRuleEditorState,
};
use crate::views::settings::value_presentation_section_helpers::{
    build_preview_options, compute_timestamp_preview, draft_from_stored, TimestampDisplayDraft,
    TimestampPreviewResult,
};

/// Which of the section's selects is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionSelect {
    Format,
    TimeZone,
    PreviewSource,
}

/// The editing target: `'new'` or `{ index }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditingRule {
    New,
    Index(usize),
}

/// The save plan — the updater-shaped write the host applies
/// against the fresh authoritative read (T11: only the dirty
/// paths).
#[derive(Clone, Debug, PartialEq)]
pub struct SavePlan {
    /// Write the global switch + options (the `withTimestampRenderer`
    /// path).
    pub format_dirty: bool,
    /// Write the rule list (the `withValuePresentationRules` path).
    pub rules_dirty: bool,
    pub enabled: bool,
    pub options: TimestampOptions,
    pub rules: Vec<ValuePresentationRule>,
}

impl SavePlan {
    /// The updater body: apply the dirty paths over `fresh`.
    pub fn apply(
        &self,
        fresh: &StoredValuePresentationSettings,
    ) -> StoredValuePresentationSettings {
        let mut next = fresh.clone();
        if self.format_dirty {
            let options_value =
                serde_json::to_value(&self.options).unwrap_or_else(|_| serde_json::Value::Null);
            next = with_timestamp_renderer(fresh, self.enabled, &options_value);
        }
        if self.rules_dirty {
            next = with_value_presentation_rules(&next, &self.rules);
        }
        next
    }
}

/// The section's state.
#[derive(Clone, PartialEq)]
pub struct ValuePresentationSettingsSectionState {
    /// The store's last reported value (the is-dirty reference).
    pub stored: StoredValuePresentationSettings,
    /// `appliedStoredJson` — the baseline the draft last synced
    /// from (the per-path dirty checks read it, never the live
    /// store: the live value may be another window's fresh write).
    applied_stored_json: String,
    pub draft: TimestampDisplayDraft,
    pub iana_name: TextEdit,
    /// T11: another window saved while edits were pending — prompt
    /// only, never overwrite.
    pub external_update: bool,
    pub error: Option<String>,
    pub saved: bool,
    pub saving: bool,
    pub preview_interpretation: InterpretationChoice,
    pub rules_open: bool,
    /// The rule drafts (T08): saved with the panel draft.
    pub rule_drafts: Vec<ValuePresentationRule>,
    pub editing_rule: Option<EditingRule>,
    /// The inline editor's state (T469), re-armed per edit.
    pub editor: ValuePresentationRuleEditorState,
    pub open_select: Option<SectionSelect>,
}

fn stored_to_json(stored: &StoredValuePresentationSettings) -> String {
    serde_json::to_string(stored).unwrap_or_else(|_| "{}".to_owned())
}

fn parse_stored_json(json: &str) -> StoredValuePresentationSettings {
    serde_json::from_str(json)
        .unwrap_or_else(|_| parse_stored_value_presentation_settings(&serde_json::Value::Null))
}

fn iana_text_of(draft: &TimestampDisplayDraft) -> String {
    match &draft.options.display_time_zone {
        TimeZoneSpec::Iana { name } => name.clone(),
        _ => String::new(),
    }
}

impl ValuePresentationSettingsSectionState {
    /// The mount: the store's first read initializes the draft.
    pub fn new(stored: &StoredValuePresentationSettings) -> Self {
        let draft = draft_from_stored(stored);
        let iana = iana_text_of(&draft);
        Self {
            stored: stored.clone(),
            applied_stored_json: stored_to_json(stored),
            draft,
            iana_name: TextEdit::new(iana),
            external_update: false,
            error: None,
            saved: false,
            saving: false,
            preview_interpretation: InterpretationChoice::Native,
            rules_open: false,
            rule_drafts: stored.rules.clone().unwrap_or_default(),
            editing_rule: None,
            editor: ValuePresentationRuleEditorState::default(),
            open_select: None,
        }
    }

    /// The store's answer (the T11 effect): a change with pending
    /// edits on a path only prompts; a change the draft already
    /// echoes rebuilds it and advances the baseline.
    pub fn note_stored(&mut self, stored: &StoredValuePresentationSettings) {
        self.stored = stored.clone();
        let json = stored_to_json(stored);
        if json == self.applied_stored_json {
            return;
        }
        let new_draft = draft_from_stored(stored);
        let new_rules = stored.rules.clone().unwrap_or_default();
        let applied = parse_stored_json(&self.applied_stored_json);
        let applied_draft = draft_from_stored(&applied);
        let applied_rules = applied.rules.unwrap_or_default();
        let options = self.options_to_save();
        // A path is unsaved when it differs from BOTH the last
        // synced value and the new saved value (own save echoes and
        // pure external updates are not unsaved edits).
        let format_unsaved = (self.draft.enabled != applied_draft.enabled
            || options != applied_draft.options)
            && (self.draft.enabled != new_draft.enabled || options != new_draft.options);
        let rules_unsaved = self.rule_drafts != applied_rules && self.rule_drafts != new_rules;
        if format_unsaved || rules_unsaved {
            self.external_update = true;
            return;
        }
        self.applied_stored_json = json;
        self.external_update = false;
        self.draft = new_draft;
        self.iana_name.text = iana_text_of(&self.draft);
        self.rule_drafts = new_rules;
        self.editing_rule = None;
        self.error = None;
        self.saved = false;
    }

    /// `optionsToSave`: the draft's options with the IANA name read
    /// live from the input (trimmed).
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

    /// The IANA name is syntactically invalid (the format error).
    pub fn iana_format_invalid(&self) -> bool {
        let name = self.iana_trimmed();
        matches!(
            self.draft.options.display_time_zone,
            TimeZoneSpec::Iana { .. }
        ) && !name.is_empty()
            && !is_valid_iana_time_zone_name(name)
    }

    /// The IANA name is well-formed but unknown (the zone error).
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

    fn saved_rules(&self) -> Vec<ValuePresentationRule> {
        self.stored.rules.clone().unwrap_or_default()
    }

    /// `isDirty` — against the CURRENT saved value.
    pub fn is_dirty(&self) -> bool {
        let saved = self.saved_draft();
        self.draft.enabled != saved.enabled
            || self.options_to_save() != saved.options
            || self.rule_drafts != self.saved_rules()
    }

    // The edits (each `setSaved(false)` where React does).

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

    /// The IANA input's edit (the `setSaved(false)` rides the kit's
    /// change event).
    pub fn iana_edit_landed(&mut self) {
        self.saved = false;
    }

    pub fn set_preview_interpretation(&mut self, interpretation: InterpretationChoice) {
        self.preview_interpretation = interpretation;
    }

    pub fn toggle_rules_open(&mut self) {
        self.rules_open = !self.rules_open;
    }

    pub fn toggle_select(&mut self, which: SectionSelect) {
        self.open_select = crate::ui::select::toggled_menu(self.open_select, which);
    }

    pub fn close_select(&mut self) {
        self.open_select = None;
    }

    // The rule list (T08).

    /// `setEditingRule`.
    pub fn set_editing_rule(&mut self, editing: Option<EditingRule>) {
        if let Some(EditingRule::Index(index)) = editing {
            let initial = self.rule_drafts.get(index);
            self.editor = ValuePresentationRuleEditorState::new(initial);
        } else {
            self.editor = ValuePresentationRuleEditorState::new(None);
        }
        self.editing_rule = editing;
    }

    /// `handleRuleSave`: append (new) or replace at the index.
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

    /// The delete (React's inline filter — no `setSaved(false)`,
    /// verbatim).
    pub fn delete_rule(&mut self, index: usize) {
        if index < self.rule_drafts.len() {
            self.rule_drafts.remove(index);
        }
    }

    /// The enable toggle (verbatim: no `setSaved(false)`).
    pub fn toggle_rule_enabled(&mut self, index: usize) {
        if let Some(rule) = self.rule_drafts.get_mut(index) {
            rule.enabled = !rule.enabled;
        }
    }

    /// Rendering and event delivery use the same bounds, including when
    /// the list has shrunk since the frame that created a button.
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

    /// The add button's gate: no edit in flight and under the cap.
    pub fn rules_add_gate(&self) -> bool {
        self.editing_rule.is_none() && self.rule_drafts.len() < MAX_VALUE_PRESENTATION_RULES
    }

    /// The editor's `otherNames` (the list minus the edited row).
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

    // The save.

    /// `validateDraftForSave`: the IANA gates, the options
    /// validator, the contribution's own validateConfig (when
    /// present).
    fn validate_draft_for_save(
        &mut self,
        contribution: Option<&Rc<dyn ValuePresentationContribution>>,
    ) -> Option<TimestampOptions> {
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
            let joined = problems
                .iter()
                .map(|problem| format!("{}: {}", problem.path, problem.message))
                .collect::<Vec<_>>()
                .join("; ");
            self.error = Some(format!(
                "{}: {}",
                t("settings.valuePresentation.invalidConfig"),
                joined
            ));
            return None;
        }
        if let Some(contribution) = contribution {
            if let ConfigValidationResult::Err(problems) =
                contribution.validate_config(&options_value)
            {
                let joined = problems
                    .iter()
                    .map(|problem| format!("{}: {}", problem.path, problem.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.invalidConfig"),
                    joined
                ));
                return None;
            }
        }
        Some(options)
    }

    /// `handleSave`'s decision half: the three gates, the defensive
    /// rule re-validation, then the plan. `None` = refused (the
    /// error is set).
    pub fn begin_save(
        &mut self,
        contribution: Option<&Rc<dyn ValuePresentationContribution>>,
    ) -> Option<SavePlan> {
        let options = self.validate_draft_for_save(contribution)?;
        // The rule drafts re-validate once more (the editor only
        // hands back validated rules; this is the defensive check).
        for rule in &self.rule_drafts {
            let rule_value = serde_json::to_value(rule).unwrap_or_else(|_| serde_json::Value::Null);
            if let ValuePresentationRuleValidation::Err(problems) =
                validate_value_presentation_rule(&rule_value)
            {
                let joined = problems
                    .iter()
                    .map(|problem| format!("{}: {}", problem.path, problem.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.invalidConfig"),
                    joined
                ));
                return None;
            }
        }
        // The per-path dirty checks (against the synced baseline —
        // see `applied_stored_json`'s note).
        let applied = parse_stored_json(&self.applied_stored_json);
        let applied_draft = draft_from_stored(&applied);
        let applied_rules = applied.rules.unwrap_or_default();
        let format_dirty = self.draft.enabled != applied_draft.enabled
            || self.options_to_save() != applied_draft.options;
        let rules_dirty = self.rule_drafts != applied_rules;
        self.saving = true;
        self.error = None;
        Some(SavePlan {
            format_dirty,
            rules_dirty,
            enabled: self.draft.enabled,
            options,
            rules: self.rule_drafts.clone(),
        })
    }

    /// The save's success (the store's answer lands separately
    /// through `note_stored`).
    pub fn note_save_ok(&mut self) {
        self.saving = false;
        self.saved = true;
        self.external_update = false;
    }

    /// The save's failure: the old configuration stays live, the
    /// draft survives, never shown as saved.
    pub fn note_save_error(&mut self) {
        self.saving = false;
        self.saved = false;
        self.error = Some(t("settings.valuePresentation.saveFailed").to_owned());
    }

    /// `handleReset` — also the external-update prompt's "reload
    /// saved settings" (the same operation).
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

    /// The preview over the current options-to-save.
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

    /// The saved marker's face: `saved && !isDirty`.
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
