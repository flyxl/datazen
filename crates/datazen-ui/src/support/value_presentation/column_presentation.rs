
use std::collections::BTreeMap;

pub use super::contracts::ConfigValidationProblem as ColumnPresentationOverrideProblem;
use super::timestamp_config::read_nested_options;
use super::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use crate::support::value_presentation::contracts::{
    ColumnPresentationOverride, ConfigValidationResult, PreparedPresentation,
    PresentationColumnContext, PresentationEnvironment, PresentationPrepareInput,
    PresentationResult, SemanticKind, VersionedPresentationConfig,
};
use crate::support::value_presentation::presentation_plan::{
    build_one_column_plan, build_presentation_column_context, column_override_key,
    resolve_presentation_semantic_kind, PresentationPlanColumn, ValuePresentationSnapshot,
};
use crate::support::value_presentation::registry::ValuePresentationRegistry;

#[derive(Debug, PartialEq)]
pub enum ColumnPresentationOverrideValidation {
    Ok(ColumnPresentationOverride),
    Err(Vec<ColumnPresentationOverrideProblem>),
}

pub use crate::support::value_presentation::contracts::ColumnSourceBase;

pub fn validate_column_presentation_override(
    input: &serde_json::Value,
) -> ColumnPresentationOverrideValidation {
    match validate_override(input, char::is_whitespace) {
        Ok(value) => ColumnPresentationOverrideValidation::Ok(value),
        Err(problems) => ColumnPresentationOverrideValidation::Err(problems),
    }
}

pub(crate) fn validate_override(
    input: &serde_json::Value,
    whitespace: fn(char) -> bool,
) -> Result<ColumnPresentationOverride, Vec<ColumnPresentationOverrideProblem>> {
    use serde_json::Value;
    use ColumnPresentationOverrideProblem as Problem;

    let Some(object) = input.as_object() else {
        return Err(vec![Problem::new("", "expected an object")]);
    };
    let mut problems = Vec::new();
    let mode = object.get("mode").and_then(Value::as_str);
    let candidate = match mode {
        Some("inherit") => Some(ColumnPresentationOverride::Inherit),
        Some("raw") => Some(ColumnPresentationOverride::Raw),
        Some("custom") => {
            let id = object
                .get("rendererId")
                .and_then(Value::as_str)
                .map(|s| s.trim_matches(whitespace));
            let message = match id {
                None => Some("expected a string"),
                Some("") => Some("must not be empty"),
                Some(value) if value.contains(whitespace) => Some("must not contain whitespace"),
                Some(TIMESTAMP_CONTRIBUTION_ID) => None,
                Some(_) => Some("unknown renderer"),
            };
            if let Some(message) = message {
                problems.push(Problem::new("rendererId", message));
                None
            } else {
                read_nested_options(object.get("options"), &mut problems).map(|options| {
                    ColumnPresentationOverride::Custom {
                        renderer_id: TIMESTAMP_CONTRIBUTION_ID.into(),
                        options: serde_json::json!(options),
                    }
                })
            }
        }
        _ => {
            return Err(vec![Problem::new(
                "mode",
                "expected \"inherit\", \"raw\" or \"custom\"",
            )])
        }
    };
    for key in object.keys() {
        if key != "mode"
            && !(mode == Some("custom") && matches!(key.as_str(), "rendererId" | "options"))
        {
            problems.push(Problem::new(key, "unknown field"));
        }
    }
    candidate.filter(|_| problems.is_empty()).ok_or(problems)
}

pub fn column_override_from_snapshot(
    snapshot: &ValuePresentationSnapshot,
    source: Option<ColumnSourceBase<'_>>,
    column_name: &str,
) -> ColumnPresentationOverride {
    let Some(source) = source else {
        return ColumnPresentationOverride::Inherit;
    };
    snapshot
        .overrides
        .get(&column_override_key(&source.with_column(column_name)))
        .cloned()
        .unwrap_or(ColumnPresentationOverride::Inherit)
}

pub fn snapshot_without_column_override(
    snapshot: &ValuePresentationSnapshot,
    source: Option<ColumnSourceBase<'_>>,
    column_name: &str,
) -> ValuePresentationSnapshot {
    let Some(source) = source else {
        return snapshot.clone();
    };
    let key = column_override_key(&source.with_column(column_name));
    if !snapshot.overrides.contains_key(&key) {
        return snapshot.clone();
    }
    let mut overrides: BTreeMap<String, ColumnPresentationOverride> = snapshot.overrides.clone();
    overrides.remove(&key);
    ValuePresentationSnapshot {
        overrides,
        ..snapshot.clone()
    }
}

pub fn fallback_sample_for_column(
    column: &PresentationPlanColumn<'_>,
) -> Option<serde_json::Value> {
    match resolve_presentation_semantic_kind(column) {
        SemanticKind::Number => Some(serde_json::json!(1705316400000i64)),
        SemanticKind::Instant => Some(serde_json::json!("2026-01-15T14:30:00Z")),
        SemanticKind::LocalDatetime => Some(serde_json::json!("2026-01-15 14:30:00")),
        SemanticKind::Date => Some(serde_json::json!("2026-01-15")),
        SemanticKind::Time => Some(serde_json::json!("14:30:00")),
        SemanticKind::Text | SemanticKind::Other => None,
    }
}

pub fn format_column_presentation_sample_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        number @ serde_json::Value::Number(_) => number.to_string(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnPresentationPreview {
    Unavailable {
        sample: serde_json::Value,
    },
    Invalid {
        problems: Vec<ColumnPresentationOverrideProblem>,
        sample: serde_json::Value,
    },
    Text {
        text: String,
        interpretation: Option<String>,
        sample: serde_json::Value,
    },
    Unchanged {
        reason: Option<String>,
        sample: serde_json::Value,
    },
}

pub(crate) fn map_presentation_result(
    result: PresentationResult,
    sample: serde_json::Value,
) -> ColumnPresentationPreview {
    match result {
        PresentationResult::Text {
            text,
            interpretation,
        } => ColumnPresentationPreview::Text {
            text,
            interpretation,
            sample,
        },
        PresentationResult::Unchanged { reason } => {
            ColumnPresentationPreview::Unchanged { reason, sample }
        }
    }
}

pub struct ComputeColumnPresentationPreviewInput<'a> {
    pub candidate: &'a ColumnPresentationOverride,
    pub column: PresentationPlanColumn<'a>,
    pub source: Option<ColumnSourceBase<'a>>,
    pub snapshot: &'a ValuePresentationSnapshot,
    pub environment: PresentationEnvironment<'a>,
    pub sample_value: serde_json::Value,
    pub registry: &'a ValuePresentationRegistry,
}

pub fn compute_column_presentation_preview(
    input: &ComputeColumnPresentationPreviewInput<'_>,
) -> ColumnPresentationPreview {
    let sample = input.sample_value.clone();
    match input.candidate {
        ColumnPresentationOverride::Inherit => {
            let plan = build_one_column_plan(
                &input.column,
                input.source.map(|source| source.with_column(input.column.name)),
                input.snapshot,
                input.registry,
                false,
            );
            map_presentation_result(plan.present(&sample), sample)
        }
        ColumnPresentationOverride::Raw => ColumnPresentationPreview::Unchanged {
            reason: Some("raw-override".to_string()),
            sample,
        },
        ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        } => {
            let Some(contribution) = input.registry.get(renderer_id) else {
                return ColumnPresentationPreview::Unavailable { sample };
            };
            let validated = contribution.validate_config(options);
            let config = match validated {
                ConfigValidationResult::Ok(config) => config,
                ConfigValidationResult::Err(problems) => {
                    return ColumnPresentationPreview::Invalid { problems, sample };
                }
            };
            let column_context: PresentationColumnContext<'_> = build_presentation_column_context(
                &input.column,
                input
                    .source
                    .map(|source| source.with_column(input.column.name)),
            );
            let versioned = VersionedPresentationConfig {
                config_version: contribution.config_version(),
                config,
            };
            let prepared: Box<dyn PreparedPresentation> =
                contribution.prepare(&PresentationPrepareInput {
                    config: &versioned,
                    column_override: Some(input.candidate),
                    column: column_context,
                    environment: input.environment,
                });
            map_presentation_result(prepared.present(&sample), sample)
        }
    }
}
