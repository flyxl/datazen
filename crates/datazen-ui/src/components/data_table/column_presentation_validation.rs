//! Adapt the shared validators to the column editor's draft and error types.
use super::column_presentation_dialog::{ColumnPresentationOverride, TimestampOptions};
pub use crate::support::value_presentation::contracts::ConfigValidationProblem as ValidationProblem;
use crate::support::value_presentation::{
    column_presentation::validate_override, timestamp_config as config,
};
use serde_json::Value;

pub fn problem(path: impl Into<String>, message: impl Into<String>) -> ValidationProblem {
    ValidationProblem {
        path: path.into(),
        message: message.into(),
    }
}

pub fn validate_timestamp_options(
    input: &Value,
) -> Result<TimestampOptions, Vec<ValidationProblem>> {
    match config::validate_timestamp_options(input) {
        config::TimestampOptionsValidation::Err(problems) => Err(problems),
        config::TimestampOptionsValidation::Ok(options) => Ok(options),
    }
}

pub fn validate_column_presentation_override(
    input: &Value,
) -> Result<ColumnPresentationOverride, Vec<ValidationProblem>> {
    validate_override(input, |ch| ch.is_whitespace() || ch == '\u{feff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::value_presentation::column_presentation as storage;

    #[test]
    fn preserve_renderer_whitespace_and_missing_options_diagnostics() {
        let input = serde_json::json!({"mode":"custom", "rendererId":"\u{feff}datazen.timestamp"});
        assert_eq!(
            validate_column_presentation_override(&input),
            Err(vec![problem("options.", "expected an object")])
        );
        assert_eq!(
            storage::validate_column_presentation_override(&input),
            storage::ColumnPresentationOverrideValidation::Err(vec![problem(
                "rendererId",
                "unknown renderer"
            )])
        );
    }
}
