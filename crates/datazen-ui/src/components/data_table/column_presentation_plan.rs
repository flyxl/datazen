
use std::rc::Rc;

use serde_json::Value;

use super::column_presentation_dialog::{
    validate_timestamp_options, ColumnPresentationOverride, PresentationSemanticKind,
    TimestampOptions, ValuePresentationSnapshot, TIMESTAMP_CONTRIBUTION_ID,
};
use crate::support::cell_types::{resolve_cell_type, CellTypeHints};
use crate::support::formatters::number_text;
use crate::support::value_presentation::{
    column_presentation as shared, contracts, presentation_plan as runtime,
    registry::ValuePresentationRegistry,
    timestamp_contribution::TIMESTAMP_CONTRIBUTION_CONFIG_VERSION,
};
pub use runtime::{
    fallback_presentation_reason, ColumnPresentationPlan, ColumnPresentationStatus,
    PresentationEnvironmentSnapshot as PresentationEnvironment,
};
use shared::map_presentation_result;
pub use shared::ColumnPresentationPreview;

pub use contracts::OwnedColumnSource as ColumnSource;

pub type PresentationValue = Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresentationPlanColumn {
    pub name: String,
    pub data_type: Option<String>,
    pub hints: Option<CellTypeHints>,
}

pub fn column_override_key(source: &ColumnSource, column: &str) -> String {
    runtime::column_override_key(&source.with_column(column))
}

impl PresentationPlanColumn {
    fn borrowed(&self) -> runtime::PresentationPlanColumn<'_> {
        runtime::PresentationPlanColumn {
            name: &self.name,
            data_type: self.data_type.as_deref(),
            hints: self.hints.as_ref(),
            cell_type: None,
        }
    }
}

pub fn column_override_from_snapshot(
    snapshot: &ValuePresentationSnapshot,
    source: Option<&ColumnSource>,
    column_name: &str,
) -> ColumnPresentationOverride {
    shared::column_override_from_snapshot(snapshot, source.map(|s| s.base()), column_name)
}

pub fn snapshot_without_column_override(
    snapshot: &ValuePresentationSnapshot,
    source: Option<&ColumnSource>,
    column_name: &str,
) -> ValuePresentationSnapshot {
    shared::snapshot_without_column_override(snapshot, source.map(|s| s.base()), column_name)
}

pub fn resolve_presentation_semantic_kind(
    data_type: Option<&str>,
    hints: Option<&CellTypeHints>,
) -> PresentationSemanticKind {
    runtime::semantic_kind(resolve_cell_type(data_type, hints), data_type, hints)
}

pub fn fallback_sample_for_column(column: &PresentationPlanColumn) -> Option<PresentationValue> {
    shared::fallback_sample_for_column(&column.borrowed())
}

pub fn format_column_presentation_sample_value(value: &PresentationValue) -> String {
    match value {
        Value::Number(number) => number_text(number),
        _ => shared::format_column_presentation_sample_value(value),
    }
}

pub use crate::support::value_presentation::contracts::PresentationResult;

pub type TimestampPresenter = Rc<
    dyn Fn(
        &TimestampOptions,
        PresentationSemanticKind,
        &PresentationValue,
        &PresentationEnvironment,
    ) -> PresentationResult,
>;

struct PreviewTimestamp {
    options: TimestampOptions,
    kind: PresentationSemanticKind,
    environment: PresentationEnvironment,
    presenter: Option<TimestampPresenter>,
}

impl contracts::PreparedPresentation for PreviewTimestamp {
    fn present(&self, value: &PresentationValue) -> PresentationResult {
        match &self.presenter {
            Some(present) => present(&self.options, self.kind, value, &self.environment),
            None => PresentationResult::unchanged("plan-error"),
        }
    }
}

pub fn build_column_presentation_plan(
    column: &PresentationPlanColumn,
    source: Option<&ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    registry: &ValuePresentationRegistry,
    presenter: Option<&TimestampPresenter>,
) -> ColumnPresentationPlan {
    build_plan(column, source, snapshot, registry, presenter, true)
}

pub(super) fn build_plan(
    column: &PresentationPlanColumn,
    source: Option<&ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    registry: &ValuePresentationRegistry,
    presenter: Option<&TimestampPresenter>,
    use_stored_override: bool,
) -> ColumnPresentationPlan {
    use runtime::PlanConfig;
    use ColumnPresentationStatus as Status;
    let source = source.map(|s| s.with_column(&column.name));
    let context = runtime::build_presentation_column_context(&column.borrowed(), source);
    let explicit = runtime::explicit_override_for_plan(snapshot, source, use_stored_override);
    runtime::resolve_plan(
        context,
        explicit,
        &snapshot.enabled_renderer_ids,
        |ctx| runtime::timestamp_rule_lookup(snapshot, registry, ctx),
        |id, config| {
            let contribution = registry.get(id).ok_or(Status::MissingRenderer)?;
            if id != TIMESTAMP_CONTRIBUTION_ID {
                return Err(Status::Error);
            }
            if !matches!(config, PlanConfig::Global) {
                debug_assert_eq!(
                    contribution.config_version(),
                    TIMESTAMP_CONTRIBUTION_CONFIG_VERSION
                );
            }
            let validate =
                |options| validate_timestamp_options(options).map_err(|_| Status::InvalidConfig);
            let options = match config {
                PlanConfig::Rule(options) => options.clone(),
                PlanConfig::Custom(options) => validate(options)?,
                PlanConfig::Global => {
                    let config = snapshot.configs.get(id).ok_or(Status::MissingConfig)?;
                    if config.config_version != contribution.config_version() {
                        return Err(Status::InvalidConfig);
                    }
                    validate(&config.config)?
                }
            };
            Ok(Box::new(PreviewTimestamp {
                options,
                kind: context.semantic_kind,
                environment: snapshot.environment.clone(),
                presenter: presenter.cloned(),
            }))
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn compute_column_presentation_preview(
    candidate: &ColumnPresentationOverride,
    column: &PresentationPlanColumn,
    source: Option<&ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    sample: PresentationValue,
    registry: &ValuePresentationRegistry,
    presenter: Option<&TimestampPresenter>,
) -> ColumnPresentationPreview {
    match candidate {
        ColumnPresentationOverride::Inherit => {
            let plan = build_plan(column, source, snapshot, registry, presenter, false);
            map_presentation_result(plan.present(&sample), sample)
        }
        ColumnPresentationOverride::Raw => ColumnPresentationPreview::Unchanged {
            reason: Some("raw-override".to_owned()),
            sample,
        },
        ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        } => {
            if registry.get(renderer_id).is_none() {
                return ColumnPresentationPreview::Unavailable { sample };
            }
            if renderer_id != TIMESTAMP_CONTRIBUTION_ID {
                return ColumnPresentationPreview::Invalid {
                    problems: vec![super::column_presentation_dialog::problem(
                        "rendererId",
                        "unknown renderer",
                    )],
                    sample,
                };
            }
            match validate_timestamp_options(options) {
                Err(problems) => ColumnPresentationPreview::Invalid { problems, sample },
                Ok(options) => {
                    let semantic_kind = resolve_presentation_semantic_kind(
                        column.data_type.as_deref(),
                        column.hints.as_ref(),
                    );
                    let result = match presenter {
                        Some(presenter) => {
                            presenter(&options, semantic_kind, &sample, &snapshot.environment)
                        }
                        None => PresentationResult::unchanged("plan-error"),
                    };
                    map_presentation_result(result, sample)
                }
            }
        }
    }
}
