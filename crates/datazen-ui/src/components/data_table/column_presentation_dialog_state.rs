

use rune::TextEdit;

use crate::support::value_presentation::contracts::problems_summary;

use super::column_presentation_dialog::{
    draft_from_column_override, draft_to_column_override, global_timestamp_options_from_snapshot,
    validate_column_presentation_draft, validate_column_presentation_override,
    ColumnPresentationDraft, ColumnPresentationOverride, InterpretationChoice, PresentationMode,
    PresentationSemanticKind, SourceTimeZoneChoice, TimeZoneKindChoice, TimeZoneSpec,
    TimestampInterpretation, TimestampOptions, TimestampOutputFormat, ValidationProblem,
    ValuePresentationSnapshot, DEFAULT_DISPLAY_IANA_NAME, TIMESTAMP_CONTRIBUTION_ID,
};
use super::column_presentation_plan::{
    build_plan, column_override_from_snapshot,
    compute_column_presentation_preview, fallback_sample_for_column,
    format_column_presentation_sample_value, resolve_presentation_semantic_kind,
    ColumnPresentationPlan, ColumnPresentationPreview,
    ColumnSource, PresentationPlanColumn, PresentationValue, TimestampPresenter,
};
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::i18n::t;
use crate::support::cell_types::CellTypeHints;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnPresentationDialogConfig {
    pub column_name: String,
    pub column_type: Option<String>,
    pub cell_type_hints: Option<CellTypeHints>,
    pub source: Option<ColumnSource>,
    pub sample_value: Option<PresentationValue>,
    pub current_override: Option<ColumnPresentationOverride>,
    pub has_on_save: bool,
    pub has_on_enable_time_display: bool,
}

impl ColumnPresentationDialogConfig {
    pub fn new(column_name: impl Into<String>) -> Self {
        Self {
            column_name: column_name.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnPresentationSaveRequest {
    OnSave(ColumnPresentationOverride),
    Persist {
        source: ColumnSource,
        column_name: String,
        column_override: ColumnPresentationOverride,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnPresentationEnableRequest {
    OnEnable,
    Persist { options: TimestampOptions },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColumnPresentationDraftPatch {
    pub mode: Option<PresentationMode>,
    pub interpretation: Option<InterpretationChoice>,
    pub format: Option<TimestampOutputFormat>,
    pub display_time_zone_kind: Option<TimeZoneKindChoice>,
    pub source_time_zone_kind: Option<SourceTimeZoneChoice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnPresentationSelect {
    Interpretation,
    Format,
    DisplayTimeZone,
    SourceTimeZone,
}

#[derive(Clone, Debug)]
pub struct ColumnPresentationDialogState {
    config: ColumnPresentationDialogConfig,
    open: bool,
    open_epoch: u64,
    draft: ColumnPresentationDraft,
    display_iana_name: TextEdit,
    source_iana_name: TextEdit,
    open_selects: std::collections::HashSet<ColumnPresentationSelect>,
    error: Option<String>,
    saving: bool,
    enabling: bool,
    enable_error: Option<String>,
    save_requests: Vec<ColumnPresentationSaveRequest>,
    enable_requests: Vec<ColumnPresentationEnableRequest>,
}

impl ColumnPresentationDialogState {
    pub fn new(config: ColumnPresentationDialogConfig) -> Self {
        let kind = resolve_presentation_semantic_kind(
            config.column_type.as_deref(),
            config.cell_type_hints.as_ref(),
        );
        let draft = draft_from_column_override(&ColumnPresentationOverride::Inherit, None, kind);
        Self {
            display_iana_name: TextEdit::new(draft.display_iana_name.clone()),
            source_iana_name: TextEdit::new(draft.source_iana_name.clone()),
            config,
            open: false,
            open_epoch: 0,
            draft,
            open_selects: Default::default(),
            error: None,
            saving: false,
            enabling: false,
            enable_error: None,
            save_requests: Vec::new(),
            enable_requests: Vec::new(),
        }
    }

    pub fn config(&self) -> &ColumnPresentationDialogConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: ColumnPresentationDialogConfig) {
        self.config = config;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open_epoch(&self) -> u64 {
        self.open_epoch
    }

    pub fn draft(&self) -> ColumnPresentationDraft {
        let mut draft = self.draft.clone();
        draft.display_iana_name = self.display_iana_name.text.clone();
        draft.source_iana_name = self.source_iana_name.text.clone();
        draft
    }

    pub fn display_iana_name_edit(&mut self) -> &mut TextEdit {
        &mut self.display_iana_name
    }

    pub fn display_iana_name_edit_ref(&self) -> &TextEdit {
        &self.display_iana_name
    }

    pub fn source_iana_name_edit(&mut self) -> &mut TextEdit {
        &mut self.source_iana_name
    }

    pub fn source_iana_name_edit_ref(&self) -> &TextEdit {
        &self.source_iana_name
    }

    pub fn set_display_iana_name(&mut self, name: impl Into<String>) {
        self.display_iana_name = TextEdit::new(name.into());
    }

    pub fn set_source_iana_name(&mut self, name: impl Into<String>) {
        self.source_iana_name = TextEdit::new(name.into());
    }

    pub fn is_select_open(&self, which: ColumnPresentationSelect) -> bool {
        self.open_selects.contains(&which)
    }

    pub fn set_select_open(&mut self, which: ColumnPresentationSelect, open: bool) {
        if open {
            self.open_selects.insert(which);
        } else {
            self.open_selects.remove(&which);
        }
    }

    pub fn toggle_select(&mut self, which: ColumnPresentationSelect) {
        let open = !self.is_select_open(which);
        self.set_select_open(which, open);
    }

    pub fn choose_select(&mut self, which: ColumnPresentationSelect, value: &str) {
        use ColumnPresentationSelect as Field;
        let mut patch = ColumnPresentationDraftPatch::default();
        match which {
            Field::Interpretation => patch.interpretation = InterpretationChoice::from_str(value),
            Field::Format => patch.format = TimestampOutputFormat::from_str(value),
            Field::DisplayTimeZone => {
                patch.display_time_zone_kind = TimeZoneKindChoice::from_str(value)
            }
            Field::SourceTimeZone => {
                patch.source_time_zone_kind = SourceTimeZoneChoice::from_str(value)
            }
        }
        if patch != ColumnPresentationDraftPatch::default() {
            self.set_select_open(which, false);
            self.update_draft(patch);
        }
    }

    crate::state_macros::getters! {
        pub error: Option<&str> => as_deref;
        pub saving: bool;
        pub enabling: bool;
        pub enable_error: Option<&str> => as_deref;
        pub save_requests: &[ColumnPresentationSaveRequest] => borrow;
        pub enable_requests: &[ColumnPresentationEnableRequest] => borrow;
    }

    pub fn take_save_requests(&mut self) -> Vec<ColumnPresentationSaveRequest> {
        std::mem::take(&mut self.save_requests)
    }

    pub fn take_enable_requests(&mut self) -> Vec<ColumnPresentationEnableRequest> {
        std::mem::take(&mut self.enable_requests)
    }


    pub fn open_dialog(&mut self, snapshot: &ValuePresentationSnapshot) {
        let draft = draft_from_column_override(
            &self.effective_current_override(snapshot),
            self.global_options(snapshot).as_ref(),
            self.semantic_kind(),
        );
        self.display_iana_name = TextEdit::new(draft.display_iana_name.clone());
        self.source_iana_name = TextEdit::new(draft.source_iana_name.clone());
        self.draft = draft;
        self.open = true;
        self.open_epoch += 1;
        self.error = None;
        self.enable_error = None;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn update_draft(&mut self, patch: ColumnPresentationDraftPatch) {
        if let Some(mode) = patch.mode {
            self.draft.mode = mode;
        }
        if let Some(interpretation) = patch.interpretation {
            self.draft.interpretation = interpretation;
        }
        if let Some(format) = patch.format {
            self.draft.format = format;
        }
        if let Some(kind) = patch.display_time_zone_kind {
            self.draft.display_time_zone_kind = kind;
        }
        if let Some(kind) = patch.source_time_zone_kind {
            self.draft.source_time_zone_kind = kind;
        }
        self.error = None;
    }


    pub fn plan_column(&self) -> PresentationPlanColumn {
        PresentationPlanColumn {
            name: self.config.column_name.clone(),
            data_type: self.config.column_type.clone(),
            hints: self.config.cell_type_hints.clone(),
        }
    }

    pub fn semantic_kind(&self) -> PresentationSemanticKind {
        resolve_presentation_semantic_kind(
            self.config.column_type.as_deref(),
            self.config.cell_type_hints.as_ref(),
        )
    }

    pub fn effective_current_override(
        &self,
        snapshot: &ValuePresentationSnapshot,
    ) -> ColumnPresentationOverride {
        match &self.config.current_override {
            Some(override_) => override_.clone(),
            None => column_override_from_snapshot(
                snapshot,
                self.config.source.as_ref(),
                &self.config.column_name,
            ),
        }
    }

    pub fn global_options(&self, snapshot: &ValuePresentationSnapshot) -> Option<TimestampOptions> {
        global_timestamp_options_from_snapshot(snapshot)
    }

    pub fn time_enabled(&self, snapshot: &ValuePresentationSnapshot) -> bool {
        snapshot
            .enabled_renderer_ids
            .iter()
            .any(|id| id == TIMESTAMP_CONTRIBUTION_ID)
    }

    pub fn contribution_missing(&self, registry: &ValuePresentationRegistry) -> bool {
        registry.get(TIMESTAMP_CONTRIBUTION_ID).is_none()
    }

    pub fn sample(&self) -> (PresentationValue, bool) {
        let sample = match &self.config.sample_value {
            Some(value) => value.clone(),
            None => {
                fallback_sample_for_column(&self.plan_column()).unwrap_or(PresentationValue::Null)
            }
        };
        let has_sample = sample != PresentationValue::Null || self.config.sample_value.is_some();
        (sample, has_sample)
    }

    pub fn sample_text(&self) -> String {
        let (sample, _) = self.sample();
        format_column_presentation_sample_value(&sample)
    }

    pub fn candidate(&self) -> ColumnPresentationOverride {
        draft_to_column_override(&self.draft())
    }

    pub fn draft_problems(
        &self,
        is_known_time_zone: &dyn Fn(&str) -> bool,
    ) -> Vec<ValidationProblem> {
        validate_column_presentation_draft(&self.draft(), is_known_time_zone)
    }

    pub fn preview(
        &self,
        snapshot: &ValuePresentationSnapshot,
        registry: &ValuePresentationRegistry,
        presenter: Option<&TimestampPresenter>,
    ) -> ColumnPresentationPreview {
        let (sample, _) = self.sample();
        self.preview_sample(snapshot, registry, presenter, sample)
    }

    pub(super) fn preview_sample(
        &self,
        snapshot: &ValuePresentationSnapshot,
        registry: &ValuePresentationRegistry,
        presenter: Option<&TimestampPresenter>,
        sample: PresentationValue,
    ) -> ColumnPresentationPreview {
        compute_column_presentation_preview(
            &self.candidate(),
            &self.plan_column(),
            self.config.source.as_ref(),
            snapshot,
            sample,
            registry,
            presenter,
        )
    }

    pub fn current_plan(
        &self,
        snapshot: &ValuePresentationSnapshot,
        registry: &ValuePresentationRegistry,
        presenter: Option<&TimestampPresenter>,
    ) -> ColumnPresentationPlan {
        build_plan(
            &self.plan_column(),
            self.config.source.as_ref(),
            snapshot,
            registry,
            presenter,
            self.draft().mode != PresentationMode::Inherit,
        )
    }

    pub fn effective_source_label(&self, plan: &ColumnPresentationPlan) -> String {
        self.source_label(Some(plan))
    }

    pub(super) fn source_label(&self, inherited_plan: Option<&ColumnPresentationPlan>) -> String {
        match self.draft().mode {
            PresentationMode::Custom | PresentationMode::Raw => {
                t("columnPresentation.source.override").to_owned()
            }
            PresentationMode::Inherit => match inherited_plan.and_then(|plan| plan.matched_rule_name()) {
                Some(name) => t("columnPresentation.source.rule").replace("{name}", name),
                None => t("columnPresentation.source.global").to_owned(),
            },
        }
    }

    pub fn show_source_time_zone(&self) -> bool {
        matches!(
            self.draft().interpretation,
            InterpretationChoice::Text | InterpretationChoice::Native
        )
    }

    pub fn save_disabled(&self) -> bool {
        self.config.source.is_none()
    }


    pub fn save(&mut self, is_known_time_zone: &dyn Fn(&str) -> bool) {
        if self.saving {
            return;
        }
        let Some(source) = self.config.source.clone() else {
            return;
        };
        let problems = self.draft_problems(is_known_time_zone);
        if !problems.is_empty() {
            self.error = Some(format!(
                "{}: {}",
                t("settings.valuePresentation.invalidConfig"),
                problems_summary(&problems)
            ));
            return;
        }
        let candidate = self.candidate();
        let validated = match validate_column_presentation_override(&candidate.to_json()) {
            Ok(override_) => override_,
            Err(problems) => {
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.invalidConfig"),
                    problems_summary(&problems)
                ));
                return;
            }
        };
        if self.config.has_on_save {
            self.save_requests
                .push(ColumnPresentationSaveRequest::OnSave(validated));
            self.close();
            return;
        }
        self.saving = true;
        self.error = None;
        self.save_requests
            .push(ColumnPresentationSaveRequest::Persist {
                source,
                column_name: self.config.column_name.clone(),
                column_override: validated,
            });
    }

    pub fn save_succeeded(&mut self) {
        self.saving = false;
        self.close();
    }

    pub fn save_failed(&mut self) {
        self.saving = false;
        self.error = Some(t("settings.valuePresentation.saveFailed").to_owned());
    }


    pub fn default_enable_options(&self, snapshot: &ValuePresentationSnapshot) -> TimestampOptions {
        self.global_options(snapshot).unwrap_or(TimestampOptions {
            interpretation: TimestampInterpretation::Native,
            format: TimestampOutputFormat::Iso,
            display_time_zone: TimeZoneSpec::Local,
            source_time_zone: None,
        })
    }

    pub fn enable_time_display(&mut self, snapshot: &ValuePresentationSnapshot) {
        let options = self.default_enable_options(snapshot);
        self.enable_time_display_with(options);
    }

    pub fn enable_time_display_with(&mut self, options: TimestampOptions) {
        if self.enabling {
            return;
        }
        self.enabling = true;
        self.enable_error = None;
        if self.config.has_on_enable_time_display {
            self.enable_requests
                .push(ColumnPresentationEnableRequest::OnEnable);
            return;
        }
        self.enable_requests
            .push(ColumnPresentationEnableRequest::Persist { options });
    }

    pub fn enable_succeeded(&mut self) {
        self.enabling = false;
    }

    pub fn enable_failed(&mut self) {
        self.enabling = false;
        self.enable_error = Some(t("settings.valuePresentation.saveFailed").to_owned());
    }
}

pub const DISPLAY_IANA_PLACEHOLDER: &str = DEFAULT_DISPLAY_IANA_NAME;
