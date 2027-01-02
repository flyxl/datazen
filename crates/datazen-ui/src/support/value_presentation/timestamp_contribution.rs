
use std::rc::Rc;

use serde_json::json;

use crate::support::value_presentation::contracts::{
    ColumnPresentationOverride, ConfigValidationResult, PreparedPresentation,
    PresentationEnvironment, PresentationPrepareInput, PresentationResult, SemanticKind,
    ValuePresentationContribution, VersionedPresentationConfig,
};
use crate::support::value_presentation::temporal_math::{
    parse_unix_value, parse_wall_clock_text, parse_zoned_timestamp, wall_clock_to_instant,
    InstantParts, UnixUnit, WallClockTextParse, WallComponents,
};
use crate::support::value_presentation::timestamp_config::{
    validate_timestamp_options, TimestampInterpretation, TimestampOptions,
    TimestampOptionsValidation, UnixUnitSerde,
};
use crate::support::value_presentation::timestamp_format::{format_timestamp_output, TimeZoneSpec};

pub const TIMESTAMP_CONTRIBUTION_ID: &str = "datazen.timestamp";

pub const TIMESTAMP_CONTRIBUTION_CONFIG_VERSION: u32 = 1;

pub fn timestamp_options_to_config_value(options: &TimestampOptions) -> serde_json::Value {
    json!(options)
}

fn validate_timestamp_config(input: &serde_json::Value) -> ConfigValidationResult {
    match validate_timestamp_options(input) {
        TimestampOptionsValidation::Err(problems) => ConfigValidationResult::Err(problems),
        TimestampOptionsValidation::Ok(options) => {
            ConfigValidationResult::Ok(timestamp_options_to_config_value(&options))
        }
    }
}

fn resolve_local_spec(spec: &TimeZoneSpec, local_time_zone: &str) -> TimeZoneSpec {
    match spec {
        TimeZoneSpec::Local => TimeZoneSpec::Iana {
            name: local_time_zone.to_string(),
        },
        other => other.clone(),
    }
}

fn spec_to_zone_name(spec: &TimeZoneSpec) -> String {
    match spec {
        TimeZoneSpec::Iana { name } => name.clone(),
        _ => "UTC".to_string(),
    }
}

fn wall_parse_to_components(parsed: &WallClockTextParse) -> Option<WallComponents> {
    match parsed {
        WallClockTextParse::Datetime(wall) => Some(*wall),
        WallClockTextParse::Date(date) => Some(WallComponents {
            year: date.year,
            month: date.month,
            day: date.day,
            hour: 0,
            minute: 0,
            second: 0,
            nanos: 0,
            fraction_digits: None,
        }),
        WallClockTextParse::Time(time) => Some(WallComponents {
            year: 1970,
            month: 1,
            day: 1,
            hour: time.hour,
            minute: time.minute,
            second: time.second,
            nanos: time.nanos,
            fraction_digits: time.fraction_digits,
        }),
        WallClockTextParse::Err(_) => None,
    }
}

fn wall_text_to_instant(text: &str, source_zone_name: &str) -> Result<InstantParts, String> {
    let parsed = parse_wall_clock_text(text);
    let wall = match &parsed {
        WallClockTextParse::Err(reason) => return Err(reason.as_kebab().to_string()),
        parsed => wall_parse_to_components(parsed),
    }
    .ok_or_else(|| "invalid-format".to_string())?;
    match wall_clock_to_instant(&wall, source_zone_name) {
        Ok(instant) => Ok(instant),
        Err(reason) => Err(reason.as_kebab().to_string()),
    }
}

fn format_instant(
    instant: &InstantParts,
    options: &TimestampOptions,
    display_time_zone: &TimeZoneSpec,
    locale: &str,
) -> PresentationResult {
    let formatted = format_timestamp_output(
        instant,
        &crate::support::value_presentation::timestamp_format::TimestampFormatOptions {
            format: options.format.into(),
            display_time_zone,
            locale,
        },
    );
    match formatted {
        Ok(text) => PresentationResult::Text {
            text,
            interpretation: Some(interpretation_kind(&options.interpretation).to_string()),
        },
        Err(reason) => PresentationResult::unchanged(reason.as_kebab()),
    }
}

fn interpretation_kind(interpretation: &TimestampInterpretation) -> &'static str {
    match interpretation {
        TimestampInterpretation::Native => "native",
        TimestampInterpretation::Unix { .. } => "unix",
        TimestampInterpretation::Text => "text",
    }
}

struct TimestampPrepared {
    options: TimestampOptions,
    semantic_kind: SemanticKind,
    display_time_zone: TimeZoneSpec,
    source_zone_name: Option<String>,
    locale: String,
}

impl PreparedPresentation for TimestampPrepared {
    fn present(&self, value: &serde_json::Value) -> PresentationResult {
        if self.semantic_kind == SemanticKind::Other {
            return PresentationResult::unchanged("not-applicable");
        }
        if self.semantic_kind == SemanticKind::Number
            && !matches!(
                self.options.interpretation,
                TimestampInterpretation::Unix { .. }
            )
        {
            return PresentationResult::unchanged("not-applicable");
        }

        if value.is_null() {
            return PresentationResult::unchanged("null");
        }
        if !matches!(
            value,
            serde_json::Value::String(_) | serde_json::Value::Number(_)
        ) {
            return PresentationResult::unchanged("not-applicable");
        }

        match &self.options.interpretation {
            TimestampInterpretation::Native => {
                let Some(text) = value.as_str() else {
                    return PresentationResult::unchanged("not-applicable");
                };
                match parse_zoned_timestamp(text) {
                    Ok(instant) => format_instant(
                        &instant,
                        &self.options,
                        &self.display_time_zone,
                        &self.locale,
                    ),
                    Err(reason) => {
                        let Some(zone) = &self.source_zone_name else {
                            return PresentationResult::unchanged(reason.as_kebab());
                        };
                        match wall_text_to_instant(text, zone) {
                            Ok(instant) => format_instant(
                                &instant,
                                &self.options,
                                &self.display_time_zone,
                                &self.locale,
                            ),
                            Err(reason) => PresentationResult::unchanged(&reason),
                        }
                    }
                }
            }
            TimestampInterpretation::Unix { unit } => {
                let unit = match unit {
                    UnixUnitSerde::Seconds => UnixUnit::Seconds,
                    UnixUnitSerde::Milliseconds => UnixUnit::Milliseconds,
                };
                let parsed = match value {
                    serde_json::Value::String(text) => parse_unix_value(
                        crate::support::value_presentation::temporal_math::UnixValue::Text(text),
                        unit,
                    ),
                    serde_json::Value::Number(number) => {
                        let f64_value = number.as_f64();
                        match f64_value {
                            Some(f64_value)
                                if f64_value.is_finite()
                                    && f64_value.fract() == 0.0
                                    && f64_value.abs() <= 9_007_199_254_740_991.0 =>
                            {
                                parse_unix_value(
                                    crate::support::value_presentation::temporal_math::UnixValue::Number(f64_value),
                                    unit,
                                )
                            }
                            _ => {
                                return PresentationResult::unchanged("not-safe-integer");
                            }
                        }
                    }
                    _ => unreachable!("value gates already excluded other kinds"),
                };
                match parsed {
                    Ok(instant) => format_instant(
                        &instant,
                        &self.options,
                        &self.display_time_zone,
                        &self.locale,
                    ),
                    Err(reason) => PresentationResult::unchanged(reason.as_kebab()),
                }
            }
            TimestampInterpretation::Text => {
                let Some(text) = value.as_str() else {
                    return PresentationResult::unchanged("not-applicable");
                };
                let parsed = parse_wall_clock_text(text);
                if let WallClockTextParse::Err(reason) = parsed {
                    return PresentationResult::unchanged(reason.as_kebab());
                }
                let Some(zone) = &self.source_zone_name else {
                    return PresentationResult::unchanged("missing-source-time-zone");
                };
                let Some(wall) = wall_parse_to_components(&parsed) else {
                    return PresentationResult::unchanged("invalid-format");
                };
                match wall_clock_to_instant(&wall, zone) {
                    Ok(instant) => format_instant(
                        &instant,
                        &self.options,
                        &self.display_time_zone,
                        &self.locale,
                    ),
                    Err(reason) => PresentationResult::unchanged(reason.as_kebab()),
                }
            }
        }
    }
}

struct FixedUnchanged {
    reason: String,
}

impl PreparedPresentation for FixedUnchanged {
    fn present(&self, _value: &serde_json::Value) -> PresentationResult {
        PresentationResult::unchanged(&self.reason)
    }
}

fn resolve_effective_options(
    input: &PresentationPrepareInput<'_>,
) -> Result<TimestampOptions, &'static str> {
    if input.config.config_version != TIMESTAMP_CONTRIBUTION_CONFIG_VERSION {
        return Err("unsupported-config-version");
    }
    let global = match validate_timestamp_options(&input.config.config) {
        TimestampOptionsValidation::Ok(options) => options,
        TimestampOptionsValidation::Err(_) => return Err("invalid-config"),
    };

    match input.column_override {
        None => Ok(global),
        Some(ColumnPresentationOverride::Inherit) => Ok(global),
        Some(ColumnPresentationOverride::Raw) => Err("raw-override"),
        Some(ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        }) => {
            if renderer_id != TIMESTAMP_CONTRIBUTION_ID {
                return Err("override-target-mismatch");
            }
            match validate_timestamp_options(options) {
                TimestampOptionsValidation::Ok(custom) => Ok(custom),
                TimestampOptionsValidation::Err(_) => Err("invalid-config"),
            }
        }
    }
}

pub struct TimestampContribution;

pub fn timestamp_contribution() -> Rc<dyn ValuePresentationContribution> {
    Rc::new(TimestampContribution)
}

impl ValuePresentationContribution for TimestampContribution {
    fn id(&self) -> &str {
        TIMESTAMP_CONTRIBUTION_ID
    }

    fn config_version(&self) -> u32 {
        TIMESTAMP_CONTRIBUTION_CONFIG_VERSION
    }

    fn validate_config(&self, input: &serde_json::Value) -> ConfigValidationResult {
        validate_timestamp_config(input)
    }

    fn prepare(&self, input: &PresentationPrepareInput<'_>) -> Box<dyn PreparedPresentation> {
        let options = match resolve_effective_options(input) {
            Ok(options) => options,
            Err(reason) => {
                return Box::new(FixedUnchanged {
                    reason: reason.to_string(),
                });
            }
        };
        let PresentationEnvironment {
            locale,
            local_time_zone,
        } = input.environment;
        let display_time_zone = resolve_local_spec(&options.display_time_zone, local_time_zone);
        let source_zone_name = options
            .source_time_zone
            .as_ref()
            .map(|source| spec_to_zone_name(&resolve_local_spec(source, local_time_zone)));
        Box::new(TimestampPrepared {
            options,
            semantic_kind: input.column.semantic_kind,
            display_time_zone,
            source_zone_name,
            locale: locale.to_string(),
        })
    }
}

pub fn versioned_config(config: serde_json::Value) -> VersionedPresentationConfig {
    VersionedPresentationConfig {
        config_version: TIMESTAMP_CONTRIBUTION_CONFIG_VERSION,
        config,
    }
}
