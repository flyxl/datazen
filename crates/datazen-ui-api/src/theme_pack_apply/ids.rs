pub const THEME_PACK_STYLE_ID: &str = "datazen-theme-pack";
pub const WAPP_THEME_PACK_PREFIX: &str = "wapp:";
pub const THEME_PACK_CHANGED_EVENT: &str = "datazen:theme-pack-changed";
pub const ICON_EXTENSIONS: [&str; 3] = [".svg", ".webp", ".png"];
pub const MIME_BY_EXT: [(&str, &str); 5] = [
    (".svg", "image/svg+xml"),
    (".webp", "image/webp"),
    (".png", "image/png"),
    (".woff2", "font/woff2"),
    (".woff", "font/woff"),
];
pub const DEFAULT_MIME_TYPE: &str = "application/octet-stream";

pub fn encode_wapp_theme_pack_id(wapp_id: &str, theme_id: &str) -> String {
    format!("{WAPP_THEME_PACK_PREFIX}{wapp_id}:{theme_id}")
}

pub fn parse_wapp_theme_pack_id(pack_id: Option<&str>) -> Option<(String, String)> {
    let pack_id = pack_id?;
    let rest = pack_id.strip_prefix(WAPP_THEME_PACK_PREFIX)?;
    let separator = rest.find(':')?;
    if separator == 0 || separator == rest.len() - 1 {
        return None;
    }
    Some((
        rest[..separator].to_owned(),
        rest[separator + 1..].to_owned(),
    ))
}

pub fn mime_for_path(path: &str) -> &'static str {
    let extension = match path.rfind('.') {
        Some(index) => &path[index..],
        None => "",
    };
    let extension = extension.to_lowercase();
    for (candidate, mime) in MIME_BY_EXT.iter() {
        if *candidate == extension {
            return mime;
        }
    }
    DEFAULT_MIME_TYPE
}

pub fn join_relative_path(base_dir: &str, reference: &str) -> String {
    let prefix = if reference.starts_with('/') || base_dir.is_empty() {
        String::new()
    } else {
        format!("{base_dir}/")
    };
    let joined = format!("{prefix}{reference}");
    let mut stack: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            stack.pop();
            continue;
        }
        stack.push(segment);
    }
    stack.join("/")
}

#[cfg(test)]
mod tests;
