use super::ids::mime_for_path;

fn is_css_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn find_url_refs(css: &str) -> Vec<(usize, usize, String)> {
    let bytes = css.as_bytes();
    let mut refs = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if index + 3 <= bytes.len() && bytes[index..index + 3].eq_ignore_ascii_case(b"url") {
            let mut cursor = index + 3;
            while cursor < bytes.len() && is_css_whitespace(bytes[cursor]) {
                cursor += 1;
            }
            if cursor < bytes.len() && bytes[cursor] == b'(' {
                cursor += 1;
                while cursor < bytes.len() && is_css_whitespace(bytes[cursor]) {
                    cursor += 1;
                }
                let quote =
                    if cursor < bytes.len() && (bytes[cursor] == b'\'' || bytes[cursor] == b'"') {
                        let quote = bytes[cursor];
                        cursor += 1;
                        Some(quote)
                    } else {
                        None
                    };
                let value_start = cursor;
                while cursor < bytes.len() {
                    let byte = bytes[cursor];
                    if byte == b')' || byte == b'\'' || byte == b'"' {
                        break;
                    }
                    cursor += 1;
                }
                let value_end = cursor;
                let mut closed = false;
                if let Some(quote) = quote {
                    if cursor < bytes.len() && bytes[cursor] == quote {
                        cursor += 1;
                        while cursor < bytes.len() && is_css_whitespace(bytes[cursor]) {
                            cursor += 1;
                        }
                        closed = cursor < bytes.len() && bytes[cursor] == b')';
                        if closed {
                            cursor += 1;
                        }
                    }
                } else if cursor < bytes.len() && bytes[cursor] == b')' {
                    closed = true;
                    cursor += 1;
                }
                if closed && value_end > value_start {
                    refs.push((index, cursor, css[value_start..value_end].to_owned()));
                    index = cursor;
                    continue;
                }
            }
        }
        index += 1;
    }
    refs
}

pub fn rewrite_css_urls<F, B>(css: &str, read_file: F, blob_url: B) -> Result<String, String>
where
    F: Fn(&str) -> Option<Vec<u8>>,
    B: Fn(&[u8], &str, &str) -> String,
{
    let mut replacements = Vec::new();
    for (start, end, raw) in find_url_refs(css) {
        let reference = raw.trim();
        let lower = reference.to_lowercase();
        if lower.starts_with("http:") || lower.starts_with("https:") {
            return Err(format!("Remote font URL not allowed: {reference}"));
        }
        if reference.starts_with("blob:") || reference.starts_with("data:") {
            continue;
        }
        let relative_path = reference.strip_prefix("./").unwrap_or(reference);
        let bytes = match read_file(relative_path) {
            Some(bytes) => bytes,
            None => return Err(format!("Font file not found in pack: {relative_path}")),
        };
        let mime = mime_for_path(relative_path);
        let url = blob_url(&bytes, relative_path, mime);
        replacements.push((start, end, url));
    }
    if replacements.is_empty() {
        return Ok(css.to_owned());
    }
    let mut result = css.to_owned();
    for (start, end, url) in replacements.into_iter().rev() {
        result = format!("{}url(\"{}\"){}", &result[..start], url, &result[end..]);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
