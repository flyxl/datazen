use serde_json::{json, Value};

use super::normalize::{
    is_unknown_version_value_presentation, next_value_presentation_revision,
    normalize_loaded_settings, normalize_settings_language, parse_stored_value_presentation,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRecovery {
    RetryWithoutPack,
    Fail,
}

pub fn load_fence(current: &mut u64) -> u64 {
    *current = current.wrapping_add(1);
    *current
}

pub fn load_fence_current(generation: u64, current: u64) -> bool {
    generation == current
}

pub fn theme_recovery(pack_id: Option<&str>) -> LoadRecovery {
    match pack_id {
        Some(pack) if !pack.is_empty() => LoadRecovery::RetryWithoutPack,
        _ => LoadRecovery::Fail,
    }
}

pub fn persist_merge(next: &Value, saved: Option<&Value>) -> Value {
    let mut merged = next.clone();
    if let Some(Value::Object(saved)) = saved {
        if let Value::Object(target) = &mut merged {
            for (key, value) in saved {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    let language = merged
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("en");
    merged["language"] = json!(normalize_settings_language(language));
    let presentation = merged.get("valuePresentation");
    merged["valuePresentation"] = parse_stored_value_presentation(presentation);
    merged
}

pub fn update_settings_merge(current: &Value, partial: &Value) -> Value {
    let mut merged = current.clone();
    if let (Value::Object(target), Value::Object(changes)) = (&mut merged, partial) {
        for (key, value) in changes {
            target.insert(key.clone(), value.clone());
        }
    }
    let language = merged
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("en");
    merged["language"] = json!(normalize_settings_language(language));
    if let Some(theme) = partial.get("theme") {
        merged["theme"] = theme.clone();
    }
    merged
}

pub fn authoritative_read(raw: Option<&Value>) -> Option<(Value, Value)> {
    let raw = raw?;
    let object = raw.as_object()?;
    let raw_presentation = object.get("valuePresentation")?;
    Some((normalize_loaded_settings(raw), raw_presentation.clone()))
}

pub fn value_presentation_fresh(authoritative_raw: Option<&Value>, base: &Value) -> Value {
    if is_unknown_version_value_presentation(authoritative_raw) {
        authoritative_raw
            .cloned()
            .unwrap_or_else(|| parse_stored_value_presentation(Some(base)))
    } else {
        parse_stored_value_presentation(Some(base))
    }
}

pub fn settings_changed(previous: &Value, incoming: &Value, revision: u64) -> (Value, u64, bool) {
    let language = incoming
        .get("language")
        .and_then(Value::as_str)
        .unwrap_or("en");
    let presentation = parse_stored_value_presentation(incoming.get("valuePresentation"));
    let mut normalized = incoming.clone();
    normalized["language"] = json!(normalize_settings_language(language));
    normalized["valuePresentation"] = presentation.clone();
    let next_revision = next_value_presentation_revision(
        &parse_stored_value_presentation(previous.get("valuePresentation")),
        &presentation,
        revision,
    );
    let theme_changed = previous.get("theme") != incoming.get("theme");
    (normalized, next_revision, theme_changed)
}

#[cfg(test)]
mod tests;
