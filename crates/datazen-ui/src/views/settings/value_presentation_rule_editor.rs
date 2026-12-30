//! Port of
//! `packages/frontend/src/windows/settings/ValuePresentationRuleEditor.tsx`
//! (T469) — the single global rule's edit form (issue-32 T08, PRD
//! §3.1, design §5). It lives inside the ValuePresentation settings
//! section's collapsible rule list, expanded for a new rule or an
//! edit; it only edits a local draft, and the Save button hands the
//! validated rule back to the panel (the panel writes the store on
//! its own save).
//!
//! ## What maps where
//!
//! - The form → rule single source of truth is
//!   `validateValuePresentationRule`: both the save and the sample
//!   preview first build the form into unknown JSON
//!   ([`form_to_rule_input`]) and validate it; an illegal expression
//!   or configuration cannot save, and the pathed reasons list
//!   in place (an inline error, not a global toast).
//! - The sample preview runs the same road as the runtime: the
//!   validated rule's options go through the contribution's
//!   prepare / present ([`compute_rule_sample_preview`]). An
//!   all-empty sample still allows configuring (the no-sample
//!   hint) — it never invents real data.
//! - The selects are the shared kit Select (the listbox trigger;
//!   the React `data-testid` sits on the trigger, the options are
//!   reachable through the wrapper's own contract); each choose is
//!   guarded by the is-X type check ([`PatternMode::from_wire`] and
//!   friends) exactly as React's `isPatternMode` etc.
//! - The regex case switch: in regex mode the "ignore case"
//!   checkbox is the flags `'i'`; no other flag is offered (the
//!   restricted subset, see `valuePresentationRules`).
//! - `update(patch)` (every edit clears the error) is
//!   [`ValuePresentationRuleEditorState::edit_landed`] for text
//!   edits (the kit's change event) and the `set_*` setters for
//!   the choice / checkbox edits.
//! - `handleSaveRule` is
//!   [`ValuePresentationRuleEditorState::begin_save`]: the problems
//!   sentence, the duplicate-name check against `otherNames`, then
//!   the `onSave` slot.
//!
//! ## Keys
//!
//! The React `data-testid`s stay verbatim (`value-presentation-rule-
//! editor`, `-name`, `-enabled`, `-connection`, `-database`,
//! `-namespace`, the three `-table/column/type` `-mode`/`-value`/
//! `-ignore-case` triples, `-interpretation`, `-format`,
//! `-display-timezone`, `-display-iana-name`, `-source-timezone`,
//! `-source-iana-name`, the seven `-sample-*` inputs,
//! `-sample-preview`, `-sample-match`, `-error`, `-save`,
//! `-cancel`).
//!
//! Known deltas: the mode select's `fitContent`/`shrink-0` is a
//! fixed 110pt width; `title={label}` (the hover tooltip) has no
//! Rune equivalent.

// Production consumer: the ValuePresentation settings section mounts this
// editor inline and persists its validated draft through the host adapter.
mod view;
pub use view::ValuePresentationRuleEditor;
#[cfg(test)]
mod tests;

use rune::TextEdit;
use std::rc::Rc;

use serde_json::{json, Value};

pub use crate::components::presentation_choices::{
    time_zone_spec, InterpretationChoice, PatternMode, SourceTimeZoneChoice, TimeZoneKindChoice,
};
use crate::i18n::t;
use crate::support::value_presentation::contracts::{
    ColumnSource, PresentationColumnContext, PresentationEnvironment, PresentationPrepareInput,
    PresentationResult, ValuePresentationContribution, VersionedPresentationConfig,
};
use crate::support::value_presentation::presentation_plan::{
    resolve_presentation_semantic_kind, PresentationPlanColumn,
};
use crate::support::value_presentation::timestamp_config::{FormatSerde, TimestampOptions};
use crate::support::value_presentation::timestamp_contribution::timestamp_options_to_config_value;
use crate::support::value_presentation::timestamp_format::TimeZoneSpec;
use crate::support::value_presentation::value_presentation_rules::{
    match_value_presentation_rule, validate_value_presentation_rule, ValuePresentationNamePattern,
    ValuePresentationRule, ValuePresentationRuleContext, ValuePresentationRuleValidation,
};

pub fn format_as_wire(format: FormatSerde) -> &'static str {
    format.as_wire()
}

pub fn format_from_wire(value: &str) -> Option<FormatSerde> {
    FormatSerde::from_str(value)
}

/// `RuleFormState` — the local draft (React's plain-string fields
/// are the `TextEdit`s the kit edits in place).
#[derive(Clone, PartialEq)]
pub struct RuleFormState {
    pub name: TextEdit,
    pub enabled: bool,
    pub connection_id: TextEdit,
    pub database: TextEdit,
    pub namespace: TextEdit,
    pub table_mode: PatternMode,
    pub table_value: TextEdit,
    pub table_ignore_case: bool,
    pub column_mode: PatternMode,
    pub column_value: TextEdit,
    pub column_ignore_case: bool,
    pub type_mode: PatternMode,
    pub type_value: TextEdit,
    pub type_ignore_case: bool,
    pub interpretation: InterpretationChoice,
    pub format: FormatSerde,
    pub display_time_zone_kind: TimeZoneKindChoice,
    pub display_iana_name: TextEdit,
    pub source_time_zone_kind: SourceTimeZoneChoice,
    pub source_iana_name: TextEdit,
    pub sample_value: TextEdit,
    pub sample_column: TextEdit,
    pub sample_type: TextEdit,
    pub sample_connection: TextEdit,
    pub sample_database: TextEdit,
    pub sample_namespace: TextEdit,
    pub sample_table: TextEdit,
}

impl RuleFormState {
    /// `DEFAULT_FORM` with the column pattern defaulting to regex
    /// (the others default to exact).
    pub fn default_form() -> Self {
        Self {
            name: TextEdit::default(),
            enabled: true,
            connection_id: TextEdit::default(),
            database: TextEdit::default(),
            namespace: TextEdit::default(),
            table_mode: PatternMode::Exact,
            table_value: TextEdit::default(),
            table_ignore_case: false,
            column_mode: PatternMode::Regex,
            column_value: TextEdit::default(),
            column_ignore_case: false,
            type_mode: PatternMode::Exact,
            type_value: TextEdit::default(),
            type_ignore_case: false,
            interpretation: InterpretationChoice::UnixMilliseconds,
            format: FormatSerde::IsoTz,
            display_time_zone_kind: TimeZoneKindChoice::Local,
            display_iana_name: TextEdit::default(),
            source_time_zone_kind: SourceTimeZoneChoice::None,
            source_iana_name: TextEdit::default(),
            sample_value: TextEdit::default(),
            sample_column: TextEdit::default(),
            sample_type: TextEdit::default(),
            sample_connection: TextEdit::default(),
            sample_database: TextEdit::default(),
            sample_namespace: TextEdit::default(),
            sample_table: TextEdit::default(),
        }
    }
}

impl Default for RuleFormState {
    fn default() -> Self {
        Self::default_form()
    }
}

/// A pattern field's three-way projection (mode, value, ignore
/// case) from the rule's stored pattern.
fn pattern_fields(
    pattern: Option<&ValuePresentationNamePattern>,
    default_mode: PatternMode,
) -> (PatternMode, String, bool) {
    match pattern {
        None => (default_mode, String::new(), false),
        Some(ValuePresentationNamePattern::Exact { value }) => {
            (PatternMode::Exact, value.clone(), false)
        }
        Some(ValuePresentationNamePattern::Regex { source, flags }) => (
            PatternMode::Regex,
            source.clone(),
            flags.as_deref() == Some("i"),
        ),
    }
}

/// `formFromRule(rule)`.
pub fn form_from_rule(rule: &ValuePresentationRule) -> RuleFormState {
    let r#match = &rule.r#match;
    let options = &rule.options;
    let (table_mode, table_value, table_ignore_case) =
        pattern_fields(r#match.table.as_ref(), PatternMode::Exact);
    let (column_mode, column_value, column_ignore_case) =
        pattern_fields(r#match.column.as_ref(), PatternMode::Regex);
    let (type_mode, type_value, type_ignore_case) =
        pattern_fields(r#match.database_type_name.as_ref(), PatternMode::Exact);
    RuleFormState {
        name: TextEdit::new(rule.name.clone()),
        enabled: rule.enabled,
        connection_id: TextEdit::new(r#match.connection_id.clone().unwrap_or_default()),
        database: TextEdit::new(r#match.database.clone().unwrap_or_default()),
        namespace: TextEdit::new(r#match.namespace.clone().unwrap_or_default()),
        table_mode,
        table_value: TextEdit::new(table_value),
        table_ignore_case,
        column_mode,
        column_value: TextEdit::new(column_value),
        column_ignore_case,
        type_mode,
        type_value: TextEdit::new(type_value),
        type_ignore_case,
        interpretation: (&options.interpretation).into(),
        format: options.format,
        display_time_zone_kind: (&options.display_time_zone).into(),
        display_iana_name: TextEdit::new(match &options.display_time_zone {
            TimeZoneSpec::Iana { name } => name.clone(),
            _ => String::new(),
        }),
        source_time_zone_kind: options.source_time_zone.as_ref().into(),
        source_iana_name: TextEdit::new(match &options.source_time_zone {
            Some(TimeZoneSpec::Iana { name }) => name.clone(),
            _ => String::new(),
        }),
        ..RuleFormState::default_form()
    }
}

/// `patternInput(mode, value, ignoreCase)` — `None` for a blank
/// value; the trimmed exact value or the trimmed regex source with
/// `'i'` only when ignore-case is on.
pub fn pattern_input(mode: PatternMode, value: &str, ignore_case: bool) -> Option<Value> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    match mode {
        PatternMode::Exact => Some(json!({ "kind": "exact", "value": trimmed })),
        PatternMode::Regex if ignore_case => {
            Some(json!({ "kind": "regex", "source": trimmed, "flags": "i" }))
        }
        PatternMode::Regex => Some(json!({ "kind": "regex", "source": trimmed })),
    }
}

/// A blank-trimmed `Option`.
fn trim_opt(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// `formToRuleInput(form)` — the form assembled into the unknown
/// JSON the single validator reads.
pub fn form_to_rule_input(form: &RuleFormState) -> Value {
    let mut rule_match = json!({});
    for (field, text) in [
        ("connectionId", &form.connection_id),
        ("database", &form.database),
        ("namespace", &form.namespace),
    ] {
        if let Some(value) = trim_opt(&text.text) {
            rule_match[field] = json!(value);
        }
    }
    for (field, mode, value, ignore_case) in [
        (
            "table",
            form.table_mode,
            &form.table_value,
            form.table_ignore_case,
        ),
        (
            "column",
            form.column_mode,
            &form.column_value,
            form.column_ignore_case,
        ),
        (
            "databaseTypeName",
            form.type_mode,
            &form.type_value,
            form.type_ignore_case,
        ),
    ] {
        if let Some(pattern) = pattern_input(mode, &value.text, ignore_case) {
            rule_match[field] = pattern;
        }
    }

    // Keep a specified source zone for validation even if the interpretation
    // just changed. The editor must still report incompatible fields.
    let options = TimestampOptions {
        interpretation: form.interpretation.into(),
        format: form.format,
        display_time_zone: time_zone_spec(
            form.display_time_zone_kind,
            &form.display_iana_name.text,
        ),
        source_time_zone: form.source_time_zone_kind.spec(&form.source_iana_name.text),
    };
    json!({
        "name": form.name.text,
        "enabled": form.enabled,
        "match": rule_match,
        "options": options,
    })
}

/// `RuleSamplePreview`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleSamplePreview {
    /// The sample inputs are blank — configuring stays allowed.
    NoSample,
    /// No contribution is registered for the rule's renderer.
    Unavailable,
    /// The rule does not match the sample's column context.
    NotMatched,
    /// A hit: the presented text (and the interpretation it took).
    Matched {
        text: String,
        interpretation: Option<String>,
    },
    /// A hit that left the value unchanged (with the reason).
    MatchedUnchanged { reason: Option<String> },
}

/// `computeRuleSamplePreview`'s inputs.
pub struct RuleSampleInput<'a> {
    pub rule: &'a ValuePresentationRule,
    pub sample_value: &'a str,
    pub sample_column: &'a str,
    pub sample_type_name: Option<&'a str>,
    pub sample_connection_id: Option<&'a str>,
    pub sample_database: Option<&'a str>,
    pub sample_namespace: Option<&'a str>,
    pub sample_table: Option<&'a str>,
    pub contribution: Option<Rc<dyn ValuePresentationContribution>>,
    pub environment: PresentationEnvironment<'a>,
}

/// `computeRuleSamplePreview` — the sample preview runs the same
/// road as the runtime (the contribution's prepare / present).
pub fn compute_rule_sample_preview(input: &RuleSampleInput<'_>) -> RuleSamplePreview {
    let value = input.sample_value.trim();
    let column = input.sample_column.trim();
    if value.is_empty() || column.is_empty() {
        return RuleSamplePreview::NoSample;
    }
    let context = ValuePresentationRuleContext {
        connection_id: input.sample_connection_id,
        database: input.sample_database,
        namespace: input.sample_namespace,
        table: input.sample_table,
        column,
        database_type_name: input.sample_type_name,
    };
    if !match_value_presentation_rule(input.rule, &context) {
        return RuleSamplePreview::NotMatched;
    }
    let Some(contribution) = &input.contribution else {
        return RuleSamplePreview::Unavailable;
    };
    // The source context only exists when both the table and the
    // connection are present (React's own condition).
    let source = match (input.sample_table, input.sample_connection_id) {
        (Some(table), Some(connection_id)) => Some(ColumnSource {
            connection_id,
            database: input.sample_database,
            namespace: input.sample_namespace,
            table,
            column,
        }),
        _ => None,
    };
    let semantic_kind = resolve_presentation_semantic_kind(&PresentationPlanColumn {
        name: column,
        data_type: input.sample_type_name,
        cell_type: None,
        hints: None,
    });
    let config = VersionedPresentationConfig {
        config_version: contribution.config_version(),
        config: timestamp_options_to_config_value(&input.rule.options),
    };
    let prepared = contribution.prepare(&PresentationPrepareInput {
        config: &config,
        column_override: None,
        column: PresentationColumnContext {
            column_name: column,
            database_type_name: input.sample_type_name,
            semantic_kind,
            source,
        },
        environment: input.environment,
    });
    // The sample value rides as the raw string: unix parsing
    // accepts integer strings, native/text are strings already —
    // the same interpretation path as the runtime's present.
    let result = prepared.present(&Value::String(value.to_owned()));
    match result {
        PresentationResult::Text {
            text,
            interpretation,
        } => RuleSamplePreview::Matched {
            text,
            interpretation,
        },
        PresentationResult::Unchanged { reason } => RuleSamplePreview::MatchedUnchanged { reason },
    }
}

/// Which select is open (the kit contract: an enabled select opens
/// only through its on_toggle; the scrim closes through
/// on_close; a choose closes too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorSelect {
    TableMode,
    ColumnMode,
    TypeMode,
    Interpretation,
    Format,
    DisplayTimeZone,
    SourceTimeZone,
}

/// The editor's state.
#[derive(Clone, PartialEq, Default)]
pub struct ValuePresentationRuleEditorState {
    /// `null` = a new rule; `Some` = editing it (the title and the
    /// form's initial value).
    pub initial_rule: Option<ValuePresentationRule>,
    pub form: RuleFormState,
    /// The inline error (the save's refusal sentence).
    pub error: Option<String>,
    /// The open select (None = all closed).
    pub open_select: Option<EditorSelect>,
}

impl std::fmt::Debug for ValuePresentationRuleEditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValuePresentationRuleEditorState")
            .field("initial_rule", &self.initial_rule)
            .field("error", &self.error)
            .field("open_select", &self.open_select)
            .field("form.name", &self.form.name.text)
            .field("form.enabled", &self.form.enabled)
            .finish_non_exhaustive()
    }
}

/// Every committed choice clears the same inline validation message.
macro_rules! draft_setters {
    ($($method:ident => $field:ident: $ty:ty;)*) => {
        $(pub fn $method(&mut self, value: $ty) {
            self.form.$field = value;
            self.edit_landed();
        })*
    };
}

impl ValuePresentationRuleEditorState {
    /// `useState(() => initialRule === null ? DEFAULT_FORM :
    /// formFromRule(initialRule))`.
    pub fn new(initial_rule: Option<&ValuePresentationRule>) -> Self {
        Self {
            initial_rule: initial_rule.cloned(),
            form: match initial_rule {
                None => RuleFormState::default_form(),
                Some(rule) => form_from_rule(rule),
            },
            ..Self::default()
        }
    }

    /// `update(patch)`'s error half — every landed edit clears it.
    pub fn edit_landed(&mut self) {
        self.error = None;
    }

    /// The title: new vs edit.
    pub fn is_new(&self) -> bool {
        self.initial_rule.is_none()
    }

    /// `showSourceTimeZone` — the source zone only exists for the
    /// string-interpretation kinds.
    pub fn show_source_time_zone(&self) -> bool {
        matches!(
            self.form.interpretation,
            InterpretationChoice::Native | InterpretationChoice::Text
        )
    }

    /// The `useMemo`'s validation — the form assembled and run
    /// through the single validator.
    pub fn validated(&self) -> ValuePresentationRuleValidation {
        validate_value_presentation_rule(&form_to_rule_input(&self.form))
    }

    /// The `useMemo`'s sample preview over the validated rule.
    pub fn sample_preview(
        &self,
        contribution: Option<Rc<dyn ValuePresentationContribution>>,
        environment: PresentationEnvironment<'_>,
    ) -> RuleSamplePreview {
        let ValuePresentationRuleValidation::Ok(rule) = self.validated() else {
            return RuleSamplePreview::NoSample;
        };
        compute_rule_sample_preview(&RuleSampleInput {
            rule: &rule,
            sample_value: &self.form.sample_value.text,
            sample_column: &self.form.sample_column.text,
            sample_type_name: trim_opt(&self.form.sample_type.text),
            sample_connection_id: trim_opt(&self.form.sample_connection.text),
            sample_database: trim_opt(&self.form.sample_database.text),
            sample_namespace: trim_opt(&self.form.sample_namespace.text),
            sample_table: trim_opt(&self.form.sample_table.text),
            contribution,
            environment,
        })
    }

    /// `handleSaveRule`: the problems sentence (an invalid rule),
    /// the duplicate-name check, then the validated rule for the
    /// `onSave` slot.
    pub fn begin_save(&mut self, other_names: &[String]) -> Option<ValuePresentationRule> {
        match self.validated() {
            ValuePresentationRuleValidation::Err(problems) => {
                let joined = problems
                    .iter()
                    .map(|problem| format!("{}: {}", problem.path, problem.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.rules.editor.invalidRule"),
                    joined
                ));
                None
            }
            ValuePresentationRuleValidation::Ok(rule) => {
                if other_names.iter().any(|name| name == &rule.name) {
                    self.error =
                        Some(t("settings.valuePresentation.rules.editor.duplicateName").to_owned());
                    None
                } else {
                    Some(*rule)
                }
            }
        }
    }

    draft_setters! {
        set_enabled => enabled: bool;
        set_table_mode => table_mode: PatternMode;
        set_table_ignore_case => table_ignore_case: bool;
        set_column_mode => column_mode: PatternMode;
        set_column_ignore_case => column_ignore_case: bool;
        set_type_mode => type_mode: PatternMode;
        set_type_ignore_case => type_ignore_case: bool;
        set_interpretation => interpretation: InterpretationChoice;
        set_format => format: FormatSerde;
        set_display_time_zone_kind => display_time_zone_kind: TimeZoneKindChoice;
        set_source_time_zone_kind => source_time_zone_kind: SourceTimeZoneChoice;
    }

    /// The kit select contract's toggle.
    pub fn toggle_select(&mut self, which: EditorSelect) {
        self.open_select = crate::ui::select::toggled_menu(self.open_select, which);
    }

    /// The kit select contract's close (scrim + choose).
    pub fn close_select(&mut self) {
        self.open_select = None;
    }
}
