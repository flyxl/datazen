
use std::collections::BTreeMap;

use crate::support::value_presentation::column_presentation::ColumnSourceBase;
use crate::support::value_presentation::column_presentation::{
    validate_column_presentation_override, ColumnPresentationOverrideValidation,
};
use crate::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use crate::support::value_presentation::contracts::ColumnPresentationOverride;
use crate::support::value_presentation::presentation_plan::column_override_key;
use crate::support::value_presentation::settings::StoredValuePresentationSettings;

pub const MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES: usize = 200;

fn is_valid_column_override_key(key: &str) -> bool {
    let Ok(serde_json::Value::Array(parts)) = serde_json::from_str::<serde_json::Value>(key) else {
        return false;
    };
    if parts.len() != 5 {
        return false;
    }
    let is_string = |value: &serde_json::Value| value.is_string();
    let is_string_or_null = |value: &serde_json::Value| value.is_string() || value.is_null();
    is_string(&parts[0])
        && is_string_or_null(&parts[1])
        && is_string_or_null(&parts[2])
        && is_string(&parts[3])
        && is_string(&parts[4])
}

pub fn validate_stored_column_overrides(
    input: &serde_json::Value,
) -> BTreeMap<String, ColumnPresentationOverride> {
    let mut overrides: BTreeMap<String, ColumnPresentationOverride> = BTreeMap::new();
    let Some(object) = input.as_object() else {
        return overrides;
    };
    for (key, entry) in object {
        if overrides.len() >= MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES {
            break;
        }
        if !is_valid_column_override_key(key) {
            continue;
        }
        let validated = validate_column_presentation_override(entry);
        let ColumnPresentationOverrideValidation::Ok(override_value) = validated else {
            continue;
        };
        if matches!(override_value, ColumnPresentationOverride::Inherit) {
            continue;
        }
        overrides.insert(key.clone(), override_value);
    }
    overrides
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveColumnOverrideReason {
    NoSource,
    InvalidOverride,
    UnknownVersion,
    TooManyOverrides,
    SaveFailed,
}

pub type SaveColumnOverrideResult = Result<(), SaveColumnOverrideReason>;

pub struct SaveColumnOverrideInput<'a> {
    pub stored: &'a StoredValuePresentationSettings,
    pub source: Option<ColumnSourceBase<'a>>,
    pub column_name: &'a str,
    pub override_value: &'a ColumnPresentationOverride,
    pub session: &'a mut ColumnPresentationSession,
    pub persist: &'a mut dyn FnMut(&ColumnPresentationOverride) -> Result<(), ()>,
}

pub fn save_column_override(input: &mut SaveColumnOverrideInput<'_>) -> SaveColumnOverrideResult {
    let Some(source) = input.source else {
        return Err(SaveColumnOverrideReason::NoSource);
    };
    let validated = validate_column_presentation_override(
        &serde_json::to_value(input.override_value).unwrap_or(serde_json::Value::Null),
    );
    let validated = match validated {
        ColumnPresentationOverrideValidation::Ok(validated) => validated,
        ColumnPresentationOverrideValidation::Err(_) => {
            return Err(SaveColumnOverrideReason::InvalidOverride);
        }
    };
    if input.stored.version != 1 {
        return Err(SaveColumnOverrideReason::UnknownVersion);
    }
    let key = column_override_key(&source.with_column(input.column_name));
    let current_len = input
        .stored
        .column_overrides
        .as_ref()
        .map(|overrides| overrides.len())
        .unwrap_or(0);
    let current = input
        .stored
        .column_overrides
        .as_ref()
        .and_then(|overrides| overrides.get(&key));
    let is_new_key = current.is_none();
    if !matches!(validated, ColumnPresentationOverride::Inherit)
        && is_new_key
        && current_len >= MAX_VALUE_PRESENTATION_COLUMN_OVERRIDES
    {
        return Err(SaveColumnOverrideReason::TooManyOverrides);
    }
    input
        .session
        .set_column_override(source, input.column_name, &validated);

    let changed = if matches!(validated, ColumnPresentationOverride::Inherit) {
        current.is_some()
    } else {
        current != Some(&validated)
    };
    if !changed {
        input
            .session
            .clear_column_override(source, input.column_name);
        return Ok(());
    }
    if (input.persist)(&validated).is_err() {
        return Err(SaveColumnOverrideReason::SaveFailed);
    }
    input
        .session
        .clear_column_override(source, input.column_name);
    Ok(())
}
