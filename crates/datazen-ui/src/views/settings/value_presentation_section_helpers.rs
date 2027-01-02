

use serde_json::{json, Value};

use crate::support::value_presentation::contracts::{
    ColumnPresentationOverride, ConfigValidationResult, PresentationColumnContext,
    PresentationEnvironment, PresentationPrepareInput, PresentationResult, SemanticKind,
    ValuePresentationContribution, VersionedPresentationConfig,
};
use crate::support::value_presentation::settings::StoredValuePresentationSettings;
use crate::support::value_presentation::timestamp_config::{
    validate_timestamp_options, FormatSerde, TimestampInterpretation, TimestampOptions,
    TimestampOptionsValidation,
};
use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use crate::support::value_presentation::timestamp_format::TimeZoneSpec;
use crate::views::settings::value_presentation_rule_editor::InterpretationChoice;

pub const DEFAULT_TIMESTAMP_OPTIONS: TimestampOptions = TimestampOptions {
    interpretation: TimestampInterpretation::Native,
    format: FormatSerde::Iso,
    display_time_zone: TimeZoneSpec::Local,
    source_time_zone: None,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimestampDisplayDraft {
    pub enabled: bool,
    pub options: TimestampOptions,
}

pub fn draft_from_stored(stored: &StoredValuePresentationSettings) -> TimestampDisplayDraft {
    let Some(entry) = stored.renderers.get(TIMESTAMP_CONTRIBUTION_ID) else {
        return TimestampDisplayDraft {
            enabled: false,
            options: DEFAULT_TIMESTAMP_OPTIONS,
        };
    };
    TimestampDisplayDraft {
        enabled: entry.enabled,
        options: match validate_timestamp_options(&entry.options) {
            TimestampOptionsValidation::Ok(options) => options,
            TimestampOptionsValidation::Err(_) => DEFAULT_TIMESTAMP_OPTIONS,
        },
    }
}

fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            a == b && a.as_f64().map(f64::to_bits) == b.as_f64().map(f64::to_bits)
        }
        (Value::Object(a), Value::Object(b)) => same_json_members(a, b),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_json(a, b))
        }
        _ => a == b,
    }
}

fn same_json_members(
    a: &serde_json::Map<String, Value>,
    b: &serde_json::Map<String, Value>,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((ak, av), (bk, bv))| ak == bk && same_json(av, bv))
}

fn same_override(a: &ColumnPresentationOverride, b: &ColumnPresentationOverride) -> bool {
    match (a, b) {
        (
            ColumnPresentationOverride::Custom {
                renderer_id: ar,
                options: av,
            },
            ColumnPresentationOverride::Custom {
                renderer_id: br,
                options: bv,
            },
        ) => ar == br && same_json(av, bv),
        _ => a == b,
    }
}

pub(super) fn same_stored_snapshot(
    a: &StoredValuePresentationSettings,
    b: &StoredValuePresentationSettings,
) -> bool {
    a.version == b.version
        && a.rules == b.rules
        && a.renderers.len() == b.renderers.len()
        && a.renderers
            .iter()
            .zip(&b.renderers)
            .all(|((ak, av), (bk, bv))| {
                ak == bk && av.enabled == bv.enabled && same_json(&av.options, &bv.options)
            })
        && match (&a.column_overrides, &b.column_overrides) {
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b)
                        .all(|((ak, av), (bk, bv))| ak == bk && same_override(av, bv))
            }
            (None, None) => true,
            _ => false,
        }
        && same_json_members(&a.extra, &b.extra)
}

pub struct PreviewSample {
    pub value: Value,
    pub semantic_kind: SemanticKind,
}

pub fn preview_sample_for(preview: InterpretationChoice) -> PreviewSample {
    match preview {
        InterpretationChoice::Native => PreviewSample {
            value: json!("2026-01-15T14:30:00Z"),
            semantic_kind: SemanticKind::Instant,
        },
        InterpretationChoice::UnixSeconds => PreviewSample {
            value: json!(1705316400u64),
            semantic_kind: SemanticKind::Number,
        },
        InterpretationChoice::UnixMilliseconds => PreviewSample {
            value: json!(1705316400000u64),
            semantic_kind: SemanticKind::Number,
        },
        InterpretationChoice::Text => PreviewSample {
            value: json!("2026-01-15 14:30:00"),
            semantic_kind: SemanticKind::LocalDatetime,
        },
    }
}

pub fn build_preview_options(
    draft: &TimestampOptions,
    preview: InterpretationChoice,
) -> TimestampOptions {
    let source_time_zone = match preview {
        InterpretationChoice::Native => draft.source_time_zone.clone(),
        InterpretationChoice::Text => {
            Some(draft.source_time_zone.clone().unwrap_or(TimeZoneSpec::Utc))
        }
        InterpretationChoice::UnixSeconds | InterpretationChoice::UnixMilliseconds => None,
    };
    TimestampOptions {
        interpretation: preview.into(),
        format: draft.format,
        display_time_zone: draft.display_time_zone.clone(),
        source_time_zone,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimestampPreviewResult {
    Unavailable { sample: Value },
    Invalid {
        problems: Vec<(String, String)>,
        sample: Value,
    },
    Text {
        text: String,
        interpretation: Option<String>,
        sample: Value,
    },
    Unchanged {
        reason: Option<String>,
        sample: Value,
    },
}

pub fn compute_timestamp_preview(
    contribution: Option<&std::rc::Rc<dyn ValuePresentationContribution>>,
    options: &TimestampOptions,
    preview: InterpretationChoice,
    environment: PresentationEnvironment<'_>,
) -> TimestampPreviewResult {
    let sample = preview_sample_for(preview);
    let Some(contribution) = contribution else {
        return TimestampPreviewResult::Unavailable {
            sample: sample.value,
        };
    };
    let options_value = serde_json::to_value(options).unwrap_or_else(|_| Value::Null);
    match contribution.validate_config(&options_value) {
        ConfigValidationResult::Err(problems) => TimestampPreviewResult::Invalid {
            problems: problems
                .into_iter()
                .map(|problem| (problem.path, problem.message))
                .collect(),
            sample: sample.value,
        },
        ConfigValidationResult::Ok(config) => {
            let versioned = VersionedPresentationConfig {
                config_version: contribution.config_version(),
                config,
            };
            let prepared = contribution.prepare(&PresentationPrepareInput {
                config: &versioned,
                column_override: None,
                column: PresentationColumnContext {
                    column_name: "__preview__",
                    database_type_name: None,
                    semantic_kind: sample.semantic_kind,
                    source: None,
                },
                environment,
            });
            let result = prepared.present(&sample.value);
            match result {
                PresentationResult::Text {
                    text,
                    interpretation,
                } => TimestampPreviewResult::Text {
                    text,
                    interpretation,
                    sample: sample.value,
                },
                PresentationResult::Unchanged { reason } => TimestampPreviewResult::Unchanged {
                    reason,
                    sample: sample.value,
                },
            }
        }
    }
}

pub fn format_preview_sample(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    if let Some(number) = value.as_u64() {
        return number.to_string();
    }
    if let Some(number) = value.as_f64() {
        return number.to_string();
    }
    String::new()
}
