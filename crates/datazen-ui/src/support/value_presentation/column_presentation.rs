//! Port of `packages/frontend/src/lib/valuePresentation/columnPresentation.ts`
//! (issue-32 T09, design §5/§9, PRD §3.2) — the column-configuration
//! panel's pure logic.
//!
//! Three jobs, no state:
//!
//! 1. **Override validation** ([`validate_column_presentation_override`]):
//!    `inherit`/`raw` take no extra fields; `custom` only accepts the
//!    timestamp renderer `datazen.timestamp` (any other rendererId is
//!    refused rather than storing a config this panel cannot verify) and
//!    its options go through the full T02 validation — illegal options
//!    never save.
//! 2. **Preview** ([`compute_column_presentation_preview`]): the same road
//!    the runtime takes. `inherit` builds the plan with the column's
//!    still-stored override stripped (T09-BUG-001: an inherit draft
//!    previews the cleared state, so a pending-removal custom override
//!    does not shadow the rules); `raw` answers the raw fallback; `custom`
//!    goes validate → prepare → present. No source guessing for
//!    sourceless columns.
//! 3. **Sample values** ([`fallback_sample_for_column`]): the PRD §3.2
//!    anchors by semantic kind (Unix ms 1705316400000, native
//!    2026-01-15T14:30:00Z, wall text 2026-01-15 14:30:00, date, time) —
//!    the caller's real row value wins whenever it has one.
//!
//! # What maps where
//!
//! - `Object.freeze` is elided (ownership); the canonical custom override
//!   serializes its validated options back to the stored JSON shape
//!   (byte-identical to React's canonical object).
//! - `snapshotWithoutColumnOverride` returns an owned clone with the key
//!   removed (React returns the same object when nothing changes — an
//!   identity optimization ownership makes moot); the input snapshot is
//!   never mutated, which is the part the T09-BUG-001 regression pins.
//! - React's global-registry default parameter becomes an explicit
//!   argument.

use std::collections::BTreeMap;

pub use super::contracts::ConfigValidationProblem as ColumnPresentationOverrideProblem;
use super::timestamp_config::read_nested_options;
use super::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use crate::support::value_presentation::contracts::{
    ColumnPresentationOverride, ColumnSource, ConfigValidationResult, PreparedPresentation,
    PresentationColumnContext, PresentationEnvironment, PresentationPrepareInput,
    PresentationResult, SemanticKind, VersionedPresentationConfig,
};
use crate::support::value_presentation::presentation_plan::{
    build_column_presentation_plans, build_presentation_column_context, column_override_key,
    resolve_presentation_semantic_kind, BuildColumnPresentationPlansInput, PresentationPlanColumn,
    ValuePresentationSnapshot,
};
use crate::support::value_presentation::registry::ValuePresentationRegistry;

/// `validate_column_presentation_override`'s result.
#[derive(Debug, PartialEq)]
pub enum ColumnPresentationOverrideValidation {
    Ok(ColumnPresentationOverride),
    Err(Vec<ColumnPresentationOverrideProblem>),
}

/// The source-identity half of a [`ColumnSource`] (the column name is
/// supplied per call).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSourceBase<'a> {
    pub connection_id: &'a str,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: &'a str,
}

impl<'b> ColumnSourceBase<'b> {
    pub fn with_column<'a>(&self, column: &'a str) -> ColumnSource<'a>
    where
        'b: 'a,
    {
        ColumnSource {
            connection_id: self.connection_id,
            database: self.database,
            namespace: self.namespace,
            table: self.table,
            column,
        }
    }
}

/// Complete structural validation of unknown JSON input. Success returns
/// the canonical override (validated fields only — custom options come
/// back normalized, never the raw unknown); failure returns every pathed
/// problem.
pub fn validate_column_presentation_override(
    input: &serde_json::Value,
) -> ColumnPresentationOverrideValidation {
    match validate_override(input, char::is_whitespace) {
        Ok(value) => ColumnPresentationOverrideValidation::Ok(value),
        Err(problems) => ColumnPresentationOverrideValidation::Err(problems),
    }
}

/// The dialog additionally treats U+FEFF as whitespace in renderer IDs.
/// Persisted configurations retain their original whitespace policy.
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

/// The column's current override from the snapshot: `inherit` when there
/// is no source (query results) or no entry. The source identity is the
/// caller's; no guessing table sources from SQL aliases (PRD §3.2).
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

/// A copy of the snapshot with this column's override removed
/// (T09-BUG-001): an inherit draft previews against the cleared state.
/// The input snapshot is never mutated.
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

/// The PRD §3.2 anchor samples by semantic kind (only when the caller has
/// no real row value): number → Unix milliseconds anchor, instant → the
/// zoned anchor, local-datetime → wall text, date / time → their shapes;
/// text / other have no temporal sample.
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

/// A sample value's display text: null stays NULL; arrays and objects
/// render as compact JSON; scalars as their own text.
pub fn format_column_presentation_sample_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        number @ serde_json::Value::Number(_) => number.to_string(),
        other => serde_json::to_string(other).unwrap_or_else(|_| other.to_string()),
    }
}

/// The panel preview result (the T07 preview shape).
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

/// `compute_column_presentation_preview`'s input.
pub struct ComputeColumnPresentationPreviewInput<'a> {
    /// The candidate override (the panel draft); `inherit` previews the
    /// currently-effective plan with the stored override stripped.
    pub candidate: &'a ColumnPresentationOverride,
    pub column: PresentationPlanColumn<'a>,
    /// The table identity; absent for query-result columns.
    pub source: Option<ColumnSourceBase<'a>>,
    pub snapshot: &'a ValuePresentationSnapshot,
    pub environment: PresentationEnvironment<'a>,
    pub sample_value: serde_json::Value,
    pub registry: &'a ValuePresentationRegistry,
}

/// The column-configuration preview — the same road the runtime takes:
/// inherit goes through the plan builder (with the stored override
/// stripped), raw answers the raw fallback, custom goes
/// validateConfig → prepare → present through the registry.
pub fn compute_column_presentation_preview(
    input: &ComputeColumnPresentationPreviewInput<'_>,
) -> ColumnPresentationPreview {
    let sample = input.sample_value.clone();
    match input.candidate {
        ColumnPresentationOverride::Inherit => {
            let stripped =
                snapshot_without_column_override(input.snapshot, input.source, input.column.name);
            let plans = build_column_presentation_plans(
                &BuildColumnPresentationPlansInput {
                    columns: vec![input.column],
                    source: input
                        .source
                        .map(|source| source.with_column(input.column.name)),
                    snapshot: &stripped,
                },
                input.registry,
            );
            let Some(plan) = plans.into_iter().next() else {
                return ColumnPresentationPreview::Unchanged {
                    reason: Some("no-plan".to_string()),
                    sample,
                };
            };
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
