mod scan;

pub use scan::{looks_like_sql, starts_sql_statement};

pub fn extract_sql_from_response(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(inner) = scan::find_fence(trimmed, true, true) {
        return inner.trim().to_owned();
    }
    if let Some(inner) = scan::find_fence(trimmed, false, true) {
        let inner = inner.trim();
        if scan::looks_like_sql(inner) {
            return inner.to_owned();
        }
    }
    if scan::looks_like_sql(trimmed) {
        return trimmed.to_owned();
    }
    let extracted = scan::extract_sql_lines(trimmed);
    let extracted = extracted.trim();
    if !extracted.is_empty() {
        return extracted.to_owned();
    }
    trimmed.to_owned()
}

pub fn extract_sql_streaming(accumulated: &str) -> String {
    if accumulated.is_empty() {
        return String::new();
    }
    if let Some(inner) = scan::find_fence(accumulated, true, true) {
        return inner;
    }
    if let Some(inner) = scan::find_fence(accumulated, true, false) {
        return inner;
    }
    if let Some(inner) = scan::find_fence(accumulated, false, true) {
        if scan::looks_like_sql(&inner) {
            return inner;
        }
    }
    if let Some(inner) = scan::find_fence(accumulated, false, false) {
        if scan::looks_like_sql(&inner) {
            return inner;
        }
    }
    let extracted = scan::extract_sql_lines(accumulated);
    if !extracted.is_empty() {
        return extracted;
    }
    accumulated.to_owned()
}

#[cfg(test)]
mod tests;
