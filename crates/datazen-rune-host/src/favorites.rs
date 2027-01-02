
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use datazen_ui_api::FavoriteSpec;

const FAVORITE_EXTENSION: &str = "sql";
const TRASH_DIR: &str = ".trash";
const MAX_SCAN_DEPTH: usize = 16;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub struct FileFavorites {
    root: PathBuf,
    last_ulid: Mutex<[u8; 26]>,
}

impl FileFavorites {
    pub fn open(root: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(root).map_err(|error| {
            format!(
                "cannot create the favorites root {}: {error}",
                root.display()
            )
        })?;
        Ok(Self {
            root: root.to_owned(),
            last_ulid: Mutex::new([b'0'; 26]),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Vec<FavoriteSpec> {
        let mut out = Vec::new();
        let mut skipped = Vec::new();
        walk(&self.root, 0, &mut out, &mut skipped);
        out.sort_by(|a, b| b.id.cmp(&a.id));
        out
    }

    pub fn add(&self, connection: &str, title: &str, sql: &str) -> Result<String, String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("a favorite needs a title".into());
        }
        if sql.trim().is_empty() {
            return Err("a favorite needs a statement".into());
        }
        let id = self.mint_ulid();
        let file = render_favorite(connection, title, sql);
        let path = self.file_of(&id)?;
        write_atomic(&path, file.as_bytes())?;
        Ok(id)
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<(), String> {
        let title = title.trim();
        if title.is_empty() {
            return Err("a favorite needs a title".into());
        }
        let path = self.file_of(id)?;
        let content = std::fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        let parsed = parse_file(&content);
        let connection = parsed.get("connectionId").unwrap_or_default().to_owned();
        let sql = parsed.body;
        let file = render_favorite(&connection, title, &sql);
        write_atomic(&path, file.as_bytes())
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let path = self.file_of(id)?;
        if !path.is_file() {
            return Err(format!("no favorite {id}"));
        }
        let trash_dir = self.root.join(TRASH_DIR);
        std::fs::create_dir_all(&trash_dir)
            .map_err(|error| format!("cannot create {}: {error}", trash_dir.display()))?;
        let now = chrono::Utc::now();
        let stamp = now.format("%Y-%m-%dT%H-%M-%S");
        let target = trash_dir.join(format!(
            "{stamp}-{:03}__{id}.{FAVORITE_EXTENSION}",
            now.timestamp_subsec_millis()
        ));
        std::fs::rename(&path, &target)
            .map_err(|error| format!("cannot move {}: {error}", path.display()))
    }

    fn file_of(&self, id: &str) -> Result<PathBuf, String> {
        if !is_safe_stem(id) {
            return Err(format!("unsafe favorite id {id}"));
        }
        Ok(self.root.join(format!("{id}.{FAVORITE_EXTENSION}")))
    }

    fn mint_ulid(&self) -> String {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0)
            .min((1u64 << 48) - 1);
        let mut guard = self.last_ulid.lock().expect("the ULID lock");
        loop {
            let uuid = *uuid::Uuid::new_v4().as_bytes();
            let mut random = [0u8; 10];
            random.copy_from_slice(&uuid[..10]);
            let id = encode_ulid(now_ms, &random);
            let bytes = id.as_bytes().try_into().expect("26 characters");
            if bytes > *guard {
                *guard = bytes;
                return id;
            }
        }
    }
}

fn encode_ulid(timestamp_ms: u64, randomness: &[u8; 10]) -> String {
    let mut out = String::with_capacity(26);
    let ts = u128::from(timestamp_ms);
    for i in (0..10).rev() {
        out.push(ALPHABET[((ts >> (5 * i)) & 0x1F) as usize] as char);
    }
    let mut rnd = 0u128;
    for byte in randomness {
        rnd = (rnd << 8) | u128::from(*byte);
    }
    for i in (0..16).rev() {
        out.push(ALPHABET[((rnd >> (5 * i)) & 0x1F) as usize] as char);
    }
    out
}

fn is_safe_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem.len() <= 64
        && stem
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !stem.eq_ignore_ascii_case(TRASH_DIR)
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<FavoriteSpec>, skipped: &mut Vec<String>) {
    if depth > MAX_SCAN_DEPTH {
        skipped.push(dir.display().to_string());
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(&path, depth + 1, out, skipped);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some(FAVORITE_EXTENSION) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if !is_safe_stem(stem) {
            continue;
        }
        let content = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(_) => {
                skipped.push(path.display().to_string());
                continue;
            }
        };
        let parsed = parse_file(&content);
        let connection = parsed.get("connectionId").unwrap_or_default().to_owned();
        let title = parsed
            .get("title")
            .filter(|title| !title.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| stem.to_owned());
        out.push(FavoriteSpec {
            id: stem.to_owned(),
            connection,
            title,
            sql: parsed.body,
        });
    }
}

struct ParsedFavorite {
    fields: Vec<(String, String)>,
    body: String,
}

impl ParsedFavorite {
    fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

fn parse_file(content: &str) -> ParsedFavorite {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut fields = Vec::new();
    let mut consumed = 0usize;
    for line in content.split_inclusive('\n') {
        match parse_metadata_line(line) {
            Some((key, value)) => {
                fields.retain(|(k, _)| k != &key);
                fields.push((key, value));
            }
            None => break,
        }
        consumed += 1;
    }
    let body = content
        .split_inclusive('\n')
        .skip(consumed)
        .collect::<String>();
    ParsedFavorite { fields, body }
}

fn render_favorite(connection: &str, title: &str, sql: &str) -> String {
    let mut out = String::new();
    let mut line = |key: &str, value: &str| {
        out.push_str("-- ");
        out.push_str(key);
        out.push_str(": ");
        out.push_str(&escape_value(value));
        out.push('\n');
    };
    line("title", title);
    line("connectionId", connection);
    let now = chrono::Utc::now().to_rfc3339();
    line("createdAt", &now);
    line("updatedAt", &now);
    out.push_str(sql);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn parse_metadata_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let rest = trimmed.strip_prefix("--")?;
    let rest = rest.trim_start_matches([' ', '\t']);
    let (key, value) = rest.split_once(':')?;
    let key = key.trim();
    if key.is_empty() || !is_metadata_key(key) {
        return None;
    }
    Some((key.to_string(), unescape_value(value.trim())))
}

fn is_metadata_key(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn escape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("sql.tmp");
    std::fs::write(&temp, content).map_err(|error| error.to_string())?;
    std::fs::rename(&temp, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests;

#[cfg(target_os = "linux")]
pub(crate) mod toolbar_snapshot;
