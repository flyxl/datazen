#[cfg(test)]
mod tests;

use crate::query_error_redaction::redact_sensitive_text;

pub const MAX_PROMPT_SQL_LENGTH: usize = 4_000;
pub const MAX_PROMPT_ERROR_LENGTH: usize = 4_000;

fn js_slice(text: &str, limit: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= limit {
        return text.to_owned();
    }
    String::from_utf16_lossy(&units[..limit])
}

fn build_prompt_parts(
    database_type: &str,
    database: &str,
    schema: Option<&str>,
    safe_sql: &str,
    safe_error_message: &str,
) -> String {
    let mut lines = vec![
        "I need help understanding and fixing a database query error.".to_owned(),
        String::new(),
        format!("Database type: {database_type}"),
        format!("Database: {database}"),
    ];
    if let Some(schema) = schema {
        lines.push(format!("Schema: {schema}"));
    }
    lines.extend([
        String::new(),
        "SQL:".to_owned(),
        "```sql".to_owned(),
        js_slice(safe_sql, MAX_PROMPT_SQL_LENGTH),
        "```".to_owned(),
        String::new(),
        "Error:".to_owned(),
        "```".to_owned(),
        js_slice(safe_error_message, MAX_PROMPT_ERROR_LENGTH),
        "```".to_owned(),
    ]);
    lines.join("\n")
}

/// Build an unsent, redacted Native chat draft from the failed result's
/// approved owner context; the UI checks that owner before calling this.
pub fn build_native_query_error_chat_prompt(
    sql: &str,
    error_message: &str,
    database_type: &str,
    database: &str,
    schema: Option<&str>,
) -> String {
    let safe_sql = redact_sensitive_text(sql);
    let safe_error_message = redact_sensitive_text(error_message);
    build_prompt_parts(
        database_type,
        database,
        schema,
        &safe_sql,
        &safe_error_message,
    )
}
