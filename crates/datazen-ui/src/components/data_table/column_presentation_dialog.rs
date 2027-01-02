
use std::collections::HashMap;

use serde_json::Value;

pub use super::column_presentation_validation::{
    problem, validate_column_presentation_override, validate_timestamp_options, ValidationProblem,
};

pub use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;

pub const DEFAULT_DISPLAY_IANA_NAME: &str = "Asia/Shanghai";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationMode {
    Inherit,
    Raw,
    Custom,
}

pub use crate::components::presentation_choices::{
    InterpretationChoice, SourceTimeZoneChoice, TimeZoneKindChoice,
};
pub use crate::support::value_presentation::{
    contracts::{ColumnPresentationOverride, SemanticKind as PresentationSemanticKind},
    timestamp_config::{
        FormatSerde as TimestampOutputFormat, TimestampInterpretation, TimestampOptions,
        UnixUnitSerde as UnixUnit,
    },
    timestamp_format::{is_valid_iana_time_zone_name, TimeZoneSpec},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnPresentationDraft {
    pub mode: PresentationMode,
    pub interpretation: InterpretationChoice,
    pub format: TimestampOutputFormat,
    pub display_time_zone_kind: TimeZoneKindChoice,
    pub display_iana_name: String,
    pub source_time_zone_kind: SourceTimeZoneChoice,
    pub source_iana_name: String,
}

pub use crate::support::value_presentation::contracts::VersionedPresentationConfig;
pub use crate::support::value_presentation::presentation_plan::ValuePresentationSnapshot;


pub fn is_interpretation_choice(value: &str) -> bool {
    InterpretationChoice::from_str(value).is_some()
}

pub fn is_output_format(value: &str) -> bool {
    TimestampOutputFormat::from_str(value).is_some()
}

pub fn is_time_zone_kind_choice(value: &str) -> bool {
    TimeZoneKindChoice::from_str(value).is_some()
}

pub fn is_source_time_zone_choice(value: &str) -> bool {
    SourceTimeZoneChoice::from_str(value).is_some()
}


use crate::components::presentation_choices::time_zone_spec;

pub fn draft_to_timestamp_options(draft: &ColumnPresentationDraft) -> TimestampOptions {
    let display_time_zone = time_zone_spec(draft.display_time_zone_kind, &draft.display_iana_name);
    let source_time_zone = match draft.interpretation {
        InterpretationChoice::UnixSeconds | InterpretationChoice::UnixMilliseconds => None,
        _ => draft.source_time_zone_kind.spec(&draft.source_iana_name),
    };
    TimestampOptions {
        interpretation: draft.interpretation.into(),
        format: draft.format,
        display_time_zone,
        source_time_zone,
    }
}

pub fn draft_to_column_override(draft: &ColumnPresentationDraft) -> ColumnPresentationOverride {
    match draft.mode {
        PresentationMode::Inherit => ColumnPresentationOverride::Inherit,
        PresentationMode::Raw => ColumnPresentationOverride::Raw,
        PresentationMode::Custom => ColumnPresentationOverride::Custom {
            renderer_id: TIMESTAMP_CONTRIBUTION_ID.to_owned(),
            options: draft_to_timestamp_options(draft).to_json(),
        },
    }
}


pub fn validate_column_presentation_draft(
    draft: &ColumnPresentationDraft,
    is_known_time_zone: &dyn Fn(&str) -> bool,
) -> Vec<ValidationProblem> {
    if draft.mode != PresentationMode::Custom {
        return Vec::new();
    }
    let mut problems: Vec<ValidationProblem> = Vec::new();
    let check_iana =
        |kind_is_iana: bool, name: &str, path: &str, problems: &mut Vec<ValidationProblem>| {
            if !kind_is_iana {
                return;
            }
            let trimmed = name.trim();
            if trimmed.is_empty() || !is_valid_iana_time_zone_name(trimmed) {
                problems.push(problem(path, "expected a valid IANA time zone name"));
            } else if !is_known_time_zone(trimmed) {
                problems.push(problem(path, "unknown time zone name"));
            }
        };
    check_iana(
        draft.display_time_zone_kind == TimeZoneKindChoice::Iana,
        &draft.display_iana_name,
        "displayTimeZone.name",
        &mut problems,
    );
    if matches!(
        draft.interpretation,
        InterpretationChoice::Text | InterpretationChoice::Native
    ) {
        check_iana(
            draft.source_time_zone_kind == SourceTimeZoneChoice::Iana,
            &draft.source_iana_name,
            "sourceTimeZone.name",
            &mut problems,
        );
    }
    if !problems.is_empty() {
        return problems;
    }
    match validate_timestamp_options(&draft_to_timestamp_options(draft).to_json()) {
        Ok(_) => {}
        Err(option_problems) => return option_problems,
    }
    match validate_column_presentation_override(&draft_to_column_override(draft).to_json()) {
        Ok(_) => {}
        Err(override_problems) => return override_problems,
    }
    Vec::new()
}

pub fn draft_from_column_override(
    current: &ColumnPresentationOverride,
    global_options: Option<&TimestampOptions>,
    semantic_kind: PresentationSemanticKind,
) -> ColumnPresentationDraft {
    let base = ColumnPresentationDraft {
        mode: PresentationMode::Inherit,
        interpretation: if semantic_kind == PresentationSemanticKind::Number {
            InterpretationChoice::UnixMilliseconds
        } else {
            InterpretationChoice::Native
        },
        format: global_options.map_or(TimestampOutputFormat::IsoTz, |options| options.format),
        display_time_zone_kind: global_options.map_or(TimeZoneKindChoice::Local, |options| {
            (&options.display_time_zone).into()
        }),
        display_iana_name: match global_options.map(|options| &options.display_time_zone) {
            Some(TimeZoneSpec::Iana { name }) => name.clone(),
            _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
        },
        source_time_zone_kind: SourceTimeZoneChoice::None,
        source_iana_name: DEFAULT_DISPLAY_IANA_NAME.to_owned(),
    };
    match current {
        ColumnPresentationOverride::Inherit => ColumnPresentationDraft {
            mode: PresentationMode::Inherit,
            ..base
        },
        ColumnPresentationOverride::Raw => ColumnPresentationDraft {
            mode: PresentationMode::Raw,
            ..base
        },
        ColumnPresentationOverride::Custom { options, .. } => {
            let Ok(options) = validate_timestamp_options(options) else {
                return ColumnPresentationDraft {
                    mode: PresentationMode::Custom,
                    ..base
                };
            };
            ColumnPresentationDraft {
                mode: PresentationMode::Custom,
                interpretation: (&options.interpretation).into(),
                format: options.format,
                display_time_zone_kind: (&options.display_time_zone).into(),
                display_iana_name: match &options.display_time_zone {
                    TimeZoneSpec::Iana { name } => name.clone(),
                    _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
                },
                source_time_zone_kind: options.source_time_zone.as_ref().into(),
                source_iana_name: match &options.source_time_zone {
                    Some(TimeZoneSpec::Iana { name }) => name.clone(),
                    _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
                },
            }
        }
    }
}

pub fn global_timestamp_options_from_snapshot(
    snapshot: &ValuePresentationSnapshot,
) -> Option<TimestampOptions> {
    let config = snapshot.configs.get(TIMESTAMP_CONTRIBUTION_ID)?;
    validate_timestamp_options(&config.config).ok()
}
