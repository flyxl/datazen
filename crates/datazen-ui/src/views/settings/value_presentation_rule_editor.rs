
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

fn trim_opt(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleSamplePreview {
    NoSample,
    Unavailable,
    NotMatched,
    Matched {
        text: String,
        interpretation: Option<String>,
    },
    MatchedUnchanged { reason: Option<String> },
}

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

crate::ui::select::select_slot! {
    pub enum EditorSelect {
        TableMode,
        ColumnMode,
        TypeMode,
        Interpretation,
        Format,
        DisplayTimeZone,
        SourceTimeZone,
    }
    on ValuePresentationRuleEditorState;
}

#[derive(Clone, PartialEq, Default)]
pub struct ValuePresentationRuleEditorState {
    pub initial_rule: Option<ValuePresentationRule>,
    pub form: RuleFormState,
    pub error: Option<String>,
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

macro_rules! draft_setters {
    ($($method:ident => $field:ident: $ty:ty;)*) => {
        $(pub fn $method(&mut self, value: $ty) {
            self.form.$field = value;
            self.edit_landed();
        })*
    };
}

impl ValuePresentationRuleEditorState {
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

    pub fn edit_landed(&mut self) {
        self.error = None;
    }

    pub fn is_new(&self) -> bool {
        self.initial_rule.is_none()
    }

    pub fn show_source_time_zone(&self) -> bool {
        matches!(
            self.form.interpretation,
            InterpretationChoice::Native | InterpretationChoice::Text
        )
    }

    pub fn validated(&self) -> ValuePresentationRuleValidation {
        validate_value_presentation_rule(&form_to_rule_input(&self.form))
    }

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

    pub fn begin_save(&mut self, other_names: &[String]) -> Option<ValuePresentationRule> {
        match self.validated() {
            ValuePresentationRuleValidation::Err(problems) => {
                self.error = Some(format!(
                    "{}: {}",
                    t("settings.valuePresentation.rules.editor.invalidRule"),
                    crate::support::value_presentation::contracts::problems_summary(&problems)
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
}
