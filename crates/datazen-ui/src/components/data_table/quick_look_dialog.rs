

use serde_json::Value;

const BLOB_TYPE_KEYWORDS: [&str; 5] = ["blob", "binary", "bytea", "image", "raw"];

pub fn is_blob_type(type_name: &str) -> bool {
    BLOB_TYPE_KEYWORDS
        .iter()
        .any(|keyword| type_name.contains(keyword))
}

pub fn is_json_value(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Object(_) | Value::Array(_) => true,
        Value::String(text) => {
            let trimmed = text.trim();
            if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
                return false;
            }
            serde_json::from_str::<Value>(trimmed).is_ok()
        }
        Value::Number(_) | Value::Bool(_) => false,
    }
}

pub fn pretty_json(value: &Value) -> Option<String> {
    let parsed = match value {
        Value::Null => return None,
        Value::Object(_) | Value::Array(_) => value.clone(),
        Value::String(text) => {
            let trimmed = text.trim();
            if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
                return None;
            }
            match serde_json::from_str::<Value>(trimmed) {
                Ok(parsed) => parsed,
                Err(_) => return None,
            }
        }
        Value::Number(_) | Value::Bool(_) => return None,
    };
    serde_json::to_string_pretty(&parsed).ok()
}
