//! The host's SQL snippets (T3): one JSON file under the data directory,
//! written atomically. The store owns the same vocabulary the memory port
//! serves in the demo process — create refuses a duplicate name, update and
//! delete refuse an unknown one — so the two stores answer alike.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file's row shape. The UI vocabulary type stays serde-free; the store
/// owns its serialization and maps at the boundary.
#[derive(serde::Serialize, serde::Deserialize)]
struct SnippetRow {
    name: String,
    sql: String,
    #[serde(
        default,
        rename = "datazenSnippetSettingsV1",
        skip_serializing_if = "Option::is_none"
    )]
    metadata: Option<datazen_ui_api::SnippetMetadata>,
}

impl From<SnippetRow> for datazen_ui_api::Snippet {
    fn from(row: SnippetRow) -> Self {
        Self {
            name: row.name,
            sql: row.sql,
            metadata: row.metadata,
        }
    }
}

impl From<&datazen_ui_api::Snippet> for SnippetRow {
    fn from(snippet: &datazen_ui_api::Snippet) -> Self {
        Self {
            name: snippet.name.clone(),
            sql: snippet.sql.clone(),
            metadata: snippet.metadata.clone(),
        }
    }
}

/// The snippet store: a JSON array of `{name, sql}`, insertion order on disk.
pub struct FileSnippets {
    path: PathBuf,
    state: Mutex<Vec<datazen_ui_api::Snippet>>,
}

impl FileSnippets {
    pub fn open(path: &Path) -> Result<Self, String> {
        let rows = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => Vec::new(),
            Ok(text) => serde_json::from_str::<Vec<SnippetRow>>(&text)
                .map_err(|error| format!("parse {}: {error}", path.display()))?,
        };
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(rows.into_iter().map(Into::into).collect()),
        })
    }

    #[cfg(not(unix))]
    fn persist(&self, snippets: &[datazen_ui_api::Snippet]) -> Result<(), String> {
        let rows: Vec<SnippetRow> = snippets.iter().map(Into::into).collect();
        let text = serde_json::to_string_pretty(&rows)
            .map_err(|error| format!("serialize the snippets: {error}"))?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, text).map_err(|error| error.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// The snippets in insertion order.
    pub fn list(&self) -> Vec<datazen_ui_api::Snippet> {
        self.state.lock().expect("the snippets lock").clone()
    }

    /// Keep the same lock through validation, disk replacement, and
    /// publication. Failed writes must not change what list() or a retry sees.
    #[cfg(not(unix))]
    fn commit(
        &self,
        propose: impl FnOnce(&mut Vec<datazen_ui_api::Snippet>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut current = self.state.lock().expect("the snippets lock");
        let mut next = current.clone();
        propose(&mut next)?;
        self.persist(&next)?;
        *current = next;
        Ok(())
    }

    /// Create a snippet; an existing name is refused.
    #[cfg(not(unix))]
    pub fn save(&self, name: &str, sql: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("snippet name is required".into());
        }
        self.commit(|next| {
            if next.iter().any(|snippet| snippet.name == name) {
                return Err(format!("a snippet named {name} already exists"));
            }
            next.push(datazen_ui_api::Snippet {
                name: name.to_owned(),
                sql: sql.to_owned(),
                metadata: None,
            });
            Ok(())
        })
    }

    /// Change a snippet's SQL; an unknown name is refused.
    #[cfg(not(unix))]
    pub fn update(&self, name: &str, sql: &str) -> Result<(), String> {
        self.commit(|next| {
            let snippet = next
                .iter_mut()
                .find(|snippet| snippet.name == name)
                .ok_or_else(|| format!("no snippet named {name}"))?;
            snippet.sql = sql.to_owned();
            Ok(())
        })
    }

    /// Delete a snippet; an unknown name is refused.
    #[cfg(not(unix))]
    pub fn delete(&self, name: &str) -> Result<(), String> {
        self.commit(|next| {
            let before = next.len();
            next.retain(|snippet| snippet.name != name);
            if next.len() == before {
                return Err(format!("no snippet named {name}"));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "datazen-rune-snippets-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("snippets.json")
    }

    #[test]
    fn snippets_round_trip_through_the_file() {
        let path = temp_path("round-trip");
        let store = FileSnippets::open(&path).unwrap();
        store
            .save(
                "top customers",
                "SELECT * FROM customers ORDER BY spend DESC",
            )
            .unwrap();
        assert!(
            store.save("top customers", "SELECT 1").is_err(),
            "a duplicate name is refused"
        );
        store
            .save(
                "by city",
                "SELECT city, count(*) FROM customers GROUP BY city",
            )
            .unwrap();
        store
            .update(
                "by city",
                "SELECT city, count(*) AS n FROM customers GROUP BY city",
            )
            .unwrap();
        assert!(
            store.update("no such", "SELECT 1").is_err(),
            "an unknown name is refused"
        );

        // Through a fresh store over the same file: persistence.
        let store = FileSnippets::open(&path).unwrap();
        let snippets = store.list();
        assert_eq!(snippets.len(), 2);
        assert_eq!(snippets[0].name, "top customers");
        assert_eq!(
            snippets[1].sql, "SELECT city, count(*) AS n FROM customers GROUP BY city",
            "the update survived the reopen"
        );

        store.delete("top customers").unwrap();
        assert!(
            store.delete("top customers").is_err(),
            "a second delete is refused"
        );
        let store = FileSnippets::open(&path).unwrap();
        assert_eq!(store.list().len(), 1, "the delete survived the reopen");
    }

    #[test]
    #[cfg(not(unix))]
    fn failed_create_update_and_delete_leave_the_live_and_disk_snapshots_unchanged() {
        let path = temp_path("failed-writes");
        let sentinel = b"[ { \"name\": \"Existing snippet\", \"sql\": \"SELECT 1;\" } ]\n";
        std::fs::write(&path, sentinel).unwrap();
        let store = FileSnippets::open(&path).unwrap();
        let original = store.list();
        assert_eq!(original.len(), 1);

        // A directory at the temporary file path blocks the actual write
        // portably, including under an account that ignores file modes.
        let obstruction = path.with_extension("json.tmp");
        std::fs::create_dir(&obstruction).unwrap();
        let assert_unchanged = || {
            assert_eq!(store.list(), original, "no phantom in-memory change");
            assert_eq!(
                std::fs::read(&path).unwrap().as_slice(),
                &sentinel[..],
                "original bytes preserved"
            );
            assert_eq!(FileSnippets::open(&path).unwrap().list(), original);
        };
        assert!(store.save("New snippet", "SELECT 3;").is_err());
        assert_unchanged();
        assert!(store.update("Existing snippet", "SELECT 2;").is_err());
        assert_unchanged();
        assert!(store.delete("Existing snippet").is_err());
        assert_unchanged();

        std::fs::remove_dir(&obstruction).unwrap();
        store.save("New snippet", "SELECT 3;").unwrap();
        store.update("Existing snippet", "SELECT 2;").unwrap();
        let updated = store.list();
        assert_eq!(updated[0].sql, "SELECT 2;");
        assert_eq!(
            updated[1].name, "New snippet",
            "insertion order survives retry"
        );
        assert_eq!(FileSnippets::open(&path).unwrap().list(), updated);
        store.delete("Existing snippet").unwrap();
        assert_eq!(store.list().as_slice(), &updated[1..]);
        assert_eq!(
            FileSnippets::open(&path).unwrap().list().as_slice(),
            &updated[1..]
        );
    }

    #[test]
    fn an_empty_or_missing_file_starts_empty() {
        let path = temp_path("empty");
        let store = FileSnippets::open(&path).unwrap();
        assert!(store.list().is_empty(), "a missing file is an empty store");
        std::fs::write(&path, "   ").unwrap();
        let store = FileSnippets::open(&path).unwrap();
        assert!(store.list().is_empty(), "a blank file is an empty store");
    }
}

/// The supported Unix host uses one cooperative writer protocol per profile.
/// This is semantic compare-and-swap, not identity of a deleted/recreated
/// identical legacy row. Writers bypassing the sidecar are not serialized.
#[cfg(unix)]
mod latest {
    use super::{FileSnippets, SnippetRow};
    use datazen_ui_api::{
        native_legacy_snippets::{Error, Outcome, Request},
        Snippet,
    };
    use rustix::{
        fs::{open, openat, renameat, unlinkat, AtFlags, Mode, OFlags},
        io::Errno,
    };
    use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
    use serde::Deserialize;
    use serde_json::Value;
    use std::{
        fs::{File, Metadata, TryLockError},
        io::{Read, Write},
        os::unix::fs::MetadataExt,
        path::Path,
    };

    const STALE: &str = "The saved snippet changed. Open it again before editing or deleting it.";
    const INVALID: &str = "The snippet store has an invalid or ambiguous document.";
    const IO: &str = "The snippet store could not be read or written.";
    const BUSY: &str = "The snippet store is busy. Try again.";
    const TOO_LARGE: &str = "The snippet store exceeds the 8 MiB limit.";
    const DUPLICATE: &str = "A snippet with this name already exists.";

    // Bridge the existing legacy String-result API into path-free worker
    // outcomes, only via our own fixed diagnostics (never an OS error).
    fn worker_error(error: String) -> Error {
        match error.as_str() {
            BUSY => Error::Busy,
            STALE => Error::Stale,
            INVALID | DUPLICATE => Error::Invalid,
            TOO_LARGE => Error::TooLarge,
            _ => Error::Unavailable,
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Admission {
        Busy,
        Unavailable,
    }

    impl Admission {
        fn message(self) -> String {
            match self {
                Self::Busy => BUSY.into(),
                Self::Unavailable => IO.into(),
            }
        }
    }

    fn acquire(lock: &File) -> Result<(), Admission> {
        match lock.try_lock() {
            Ok(()) => Ok(()),
            Err(TryLockError::WouldBlock) => Err(Admission::Busy),
            Err(_) => Err(Admission::Unavailable),
        }
    }

    // serde_json::Value normally keeps the last duplicate member. That
    // cannot preserve peer data faithfully on a read/modify/write.
    struct StrictValue(Value);

    impl<'de> Deserialize<'de> for StrictValue {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct StrictVisitor;
            impl<'de> Visitor<'de> for StrictVisitor {
                type Value = StrictValue;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("JSON with unique object members")
                }
                fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                    Ok(StrictValue(Value::Null))
                }
                fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
                    Ok(StrictValue(Value::Bool(v)))
                }
                fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                    Ok(StrictValue(v.into()))
                }
                fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                    Ok(StrictValue(v.into()))
                }
                fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                    serde_json::Number::from_f64(v)
                        .map(|v| StrictValue(Value::Number(v)))
                        .ok_or_else(|| E::custom("invalid JSON number"))
                }
                fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                    Ok(StrictValue(Value::String(v.into())))
                }
                fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                    let mut items = Vec::new();
                    while let Some(StrictValue(value)) = seq.next_element()? {
                        items.push(value);
                    }
                    Ok(StrictValue(Value::Array(items)))
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                    let mut items = serde_json::Map::new();
                    while let Some((key, StrictValue(value))) = map.next_entry()? {
                        if items.insert(key, value).is_some() {
                            return Err(de::Error::custom("duplicate JSON object member"));
                        }
                    }
                    Ok(StrictValue(Value::Object(items)))
                }
            }
            d.deserialize_any(StrictVisitor)
        }
    }

    struct StoredRow {
        start: usize,
        bytes: Vec<u8>,
        sql: std::ops::Range<usize>,
        name: std::ops::Range<usize>,
        metadata: Option<std::ops::Range<usize>>,
    }

    // This indexes ranges only after the independent strict JSON validator
    // accepted all syntax and decoded keys. Parsed floats never reach writes.
    struct Spans<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Spans<'_> {
        fn peek(&mut self) -> Option<u8> {
            while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
                self.at += 1;
            }
            self.bytes.get(self.at).copied()
        }
        fn take(&mut self, wanted: u8) -> Result<(), String> {
            if self.peek() != Some(wanted) {
                return Err(INVALID.into());
            }
            self.at += 1;
            Ok(())
        }
        fn string(&mut self) -> Result<std::ops::Range<usize>, String> {
            self.peek();
            let start = self.at;
            self.take(b'"')?;
            while let Some(byte) = self.bytes.get(self.at).copied() {
                self.at += 1;
                if byte == b'"' {
                    return Ok(start..self.at);
                }
                if byte == 92 {
                    // JSON escape introducer; syntax already validated.
                    self.bytes.get(self.at).ok_or(INVALID)?;
                    self.at += 1;
                }
            }
            Err(INVALID.into())
        }
        fn value(&mut self) -> Result<std::ops::Range<usize>, String> {
            let first = self.peek().ok_or(INVALID)?;
            let start = self.at;
            if first == b'"' {
                return self.string();
            }
            if matches!(first, b'[' | b'{') {
                let mut nesting = 0usize;
                while let Some(byte) = self.bytes.get(self.at).copied() {
                    match byte {
                        b'"' => {
                            self.string()?;
                            continue;
                        }
                        b'[' | b'{' => nesting += 1,
                        b']' | b'}' => {
                            nesting = nesting.checked_sub(1).ok_or(INVALID)?;
                            if nesting == 0 {
                                self.at += 1;
                                return Ok(start..self.at);
                            }
                        }
                        _ => {}
                    }
                    self.at += 1;
                }
                return Err(INVALID.into());
            }
            while self
                .bytes
                .get(self.at)
                .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(*b, b',' | b']' | b'}'))
            {
                self.at += 1;
            }
            if self.at == start {
                return Err(INVALID.into());
            }
            Ok(start..self.at)
        }
        fn row(&mut self) -> Result<StoredRow, String> {
            self.peek();
            let start = self.at;
            self.take(b'{')?;
            let (mut sql, mut name, mut metadata) = (None, None, None);
            while self.peek() != Some(b'}') {
                let span = self.string()?;
                let key: String = serde_json::from_slice(&self.bytes[span]).map_err(|_| INVALID)?;
                self.take(b':')?;
                let span = self.value()?;
                let relative = (span.start - start)..(span.end - start);
                match key.as_str() {
                    "sql" => sql = Some(relative),
                    "name" => name = Some(relative),
                    "datazenSnippetSettingsV1" => metadata = Some(relative),
                    _ => {}
                }
                if self.peek() != Some(b',') {
                    break;
                }
                self.take(b',')?;
            }
            self.take(b'}')?;
            Ok(StoredRow {
                start,
                bytes: self.bytes[start..self.at].to_vec(),
                sql: sql.ok_or(INVALID)?,
                name: name.ok_or(INVALID)?,
                metadata,
            })
        }
    }

    // The legacy store had no fixture-derived cap. Keep 8 MiB for local
    // snippet templates, but never hold a cooperative lock over an unbounded
    // descriptor read or write a document the next transaction cannot read.
    const STORE_LIMIT: usize = 8 * 1024 * 1024;

    #[derive(Debug, PartialEq, Eq)]
    enum BoundedRead {
        TooLarge,
        Changed,
        Unavailable,
    }

    impl BoundedRead {
        fn message(self) -> String {
            match self {
                Self::TooLarge => TOO_LARGE.into(),
                Self::Changed => STALE.into(),
                Self::Unavailable => IO.into(),
            }
        }
    }

    fn bounded_raw(source: &File) -> Result<Vec<u8>, BoundedRead> {
        let before = source.metadata().map_err(|_| BoundedRead::Unavailable)?;
        if before.len() > STORE_LIMIT as u64 {
            return Err(BoundedRead::TooLarge);
        }
        let mut raw = Vec::new();
        source
            .take(STORE_LIMIT as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(|_| BoundedRead::Unavailable)?;
        if raw.len() > STORE_LIMIT {
            return Err(BoundedRead::TooLarge);
        }
        let after = source.metadata().map_err(|_| BoundedRead::Unavailable)?;
        if identity(&before) != identity(&after) || after.len() != raw.len() as u64 {
            return Err(BoundedRead::Changed);
        }
        Ok(raw)
    }

    fn strict_rows(source: &File) -> Result<(Vec<Snippet>, Vec<StoredRow>, Vec<u8>), String> {
        let raw = bounded_raw(source).map_err(BoundedRead::message)?;
        if raw.iter().all(u8::is_ascii_whitespace) {
            return Ok((Vec::new(), Vec::new(), raw));
        }
        let StrictValue(Value::Array(values)) =
            serde_json::from_slice(&raw).map_err(|_| INVALID)?
        else {
            return Err(INVALID.into());
        };
        let typed = rows(&values)?;
        let mut scanner = Spans { bytes: &raw, at: 0 };
        scanner.take(b'[')?;
        let mut stored = Vec::with_capacity(typed.len());
        for idx in 0..typed.len() {
            if idx != 0 {
                scanner.take(b',')?;
            }
            stored.push(scanner.row()?);
        }
        scanner.take(b']')?;
        if scanner.peek().is_some() {
            return Err(INVALID.into());
        }
        Ok((typed, stored, raw))
    }

    enum Mutation<'a> {
        Add {
            name: &'a str,
            sql: &'a str,
        },
        Edit {
            expected: &'a Snippet,
            sql: &'a str,
        },
        Delete {
            expected: &'a Snippet,
        },
        SaveSettings {
            expected: Option<&'a Snippet>,
            prefix: &'a str,
            sql: &'a str,
            description: &'a str,
        },
    }

    fn identity(m: &Metadata) -> (u64, u64, i64, i64, i64, i64, u64) {
        (
            m.dev(),
            m.ino(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
            m.len(),
        )
    }

    fn child(dir: &File, path: &Path) -> Result<Option<File>, String> {
        match openat(
            dir,
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => {
                let file = File::from(fd);
                let m = file.metadata().map_err(|_| IO)?;
                if !m.is_file() || m.nlink() != 1 {
                    return Err(IO.into());
                }
                Ok(Some(file))
            }
            Err(Errno::NOENT) => Ok(None),
            Err(_) => Err(IO.into()),
        }
    }

    fn rows(values: &[Value]) -> Result<Vec<Snippet>, String> {
        let mut names = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        values
            .iter()
            .map(|value| {
                let row: SnippetRow = serde_json::from_value(value.clone()).map_err(|_| INVALID)?;
                if row.name.trim().is_empty() || !names.insert(row.name.clone()) {
                    return Err(INVALID.into());
                }
                if let Some(meta) = row.metadata.as_ref() {
                    if uuid::Uuid::parse_str(&meta.id).is_err() || !ids.insert(meta.id.clone()) {
                        return Err(INVALID.into());
                    }
                }
                Ok(row.into())
            })
            .collect()
    }

    impl FileSnippets {
        pub fn save(&self, name: &str, sql: &str) -> Result<(), String> {
            if name.trim().is_empty() {
                return Err("snippet name is required".into());
            }
            self.mutate_latest(Mutation::Add { name, sql }).map(|_| ())
        }

        pub fn update(&self, name: &str, sql: &str) -> Result<(), String> {
            let expected = self.cached_expected(name)?;
            self.edit_expected(&expected, sql)
        }

        pub fn delete(&self, name: &str) -> Result<(), String> {
            let expected = self.cached_expected(name)?;
            self.delete_expected(&expected)
        }

        fn cached_expected(&self, name: &str) -> Result<Snippet, String> {
            let current = self.state.lock().map_err(|_| IO)?;
            let mut found = current.iter().filter(|row| row.name == name);
            let expected = found.next().ok_or(STALE)?.clone();
            if found.next().is_some() {
                return Err(INVALID.into());
            }
            Ok(expected)
        }

        pub(crate) fn edit_expected(&self, expected: &Snippet, sql: &str) -> Result<(), String> {
            self.mutate_latest(Mutation::Edit { expected, sql })
                .map(|_| ())
        }

        pub(crate) fn delete_expected(&self, expected: &Snippet) -> Result<(), String> {
            self.mutate_latest(Mutation::Delete { expected })
                .map(|_| ())
        }

        fn owned_lock(&self) -> Result<(File, File), String> {
            let parent = self
                .path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let name = Path::new(self.path.file_name().ok_or(IO)?);
            let lock_name = name.with_added_extension("lock");
            let dir = File::from(
                open(
                    parent,
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(|_| IO)?,
            );
            let private_mode = Mode::RUSR | Mode::WUSR;
            let lock = File::from(
                openat(
                    &dir,
                    &lock_name,
                    OFlags::RDWR
                        | OFlags::CREATE
                        | OFlags::NOFOLLOW
                        | OFlags::NONBLOCK
                        | OFlags::CLOEXEC,
                    private_mode,
                )
                .map_err(|_| IO)?,
            );
            let metadata = lock.metadata().map_err(|_| IO)?;
            if !metadata.is_file() || metadata.nlink() != 1 || metadata.mode() & 0o077 != 0 {
                return Err(IO.into());
            }
            acquire(&lock).map_err(Admission::message)?;
            Ok((dir, lock))
        }

        // Dedicated host recovery primitive, not a rebase of any live draft:
        // the caller's original expected Snippet remains immutable.
        pub(crate) fn refresh_latest(&self) -> Result<Vec<Snippet>, String> {
            let (dir, _lock) = self.owned_lock()?;
            let name = Path::new(self.path.file_name().ok_or(IO)?);
            let original = child(&dir, name)?;
            let (revision, current) = match original.as_ref() {
                Some(source) => (
                    Some(identity(&source.metadata().map_err(|_| IO)?)),
                    strict_rows(source)?.0,
                ),
                None => (None, Vec::new()),
            };
            let latest = child(&dir, name)?
                .as_ref()
                .map(|file| file.metadata().map(|m| identity(&m)).map_err(|_| IO))
                .transpose()?;
            if latest != revision {
                return Err(STALE.into());
            }
            *self.state.lock().map_err(|_| IO)? = current.clone();
            Ok(current)
        }

        pub(crate) fn run_legacy_request(&self, request: Request) -> Result<Outcome, Error> {
            request.validate()?;
            let change = match &request {
                Request::Refresh => {
                    return self
                        .refresh_latest()
                        .map(Outcome::Refreshed)
                        .map_err(worker_error);
                }
                Request::Add { name, sql } => Mutation::Add { name, sql },
                Request::Edit { expected, sql } => Mutation::Edit { expected, sql },
                Request::Delete { expected } => Mutation::Delete { expected },
                Request::AddSettings {
                    prefix,
                    sql,
                    description,
                } => Mutation::SaveSettings {
                    expected: None,
                    prefix,
                    sql,
                    description,
                },
                Request::EditSettings {
                    expected,
                    prefix,
                    sql,
                    description,
                } => Mutation::SaveSettings {
                    expected: Some(expected),
                    prefix,
                    sql,
                    description,
                },
            };
            let (changed, rows) = self.mutate_latest(change).map_err(worker_error)?;
            Ok(if changed {
                Outcome::Applied(rows)
            } else {
                Outcome::Unchanged(rows)
            })
        }

        fn mutate_latest(&self, change: Mutation<'_>) -> Result<(bool, Vec<Snippet>), String> {
            let (dir, _lock) = self.owned_lock()?;
            let name = Path::new(self.path.file_name().ok_or(IO)?);
            let source = child(&dir, name)?;
            let (before, (current, mut stored, mut raw)) = if let Some(source) = source.as_ref() {
                let before = identity(&source.metadata().map_err(|_| IO)?);
                (Some(before), strict_rows(source)?)
            } else {
                (None, (Vec::new(), Vec::new(), Vec::new()))
            };
            let mut next = current.clone();
            let mut write_original = false;
            let changed = match change {
                Mutation::Add { name, sql } => {
                    if current.iter().any(|row| row.name == name) {
                        return Err(DUPLICATE.into());
                    }
                    let row = Snippet {
                        name: name.into(),
                        sql: sql.into(),
                        metadata: None,
                    };
                    let bytes = serde_json::to_vec(&SnippetRow::from(&row)).map_err(|_| IO)?;
                    stored.push(StoredRow {
                        start: 0,
                        bytes,
                        sql: 0..0,
                        name: 0..0,
                        metadata: None,
                    });
                    next.push(row);
                    true
                }
                Mutation::Edit { expected, sql } => {
                    let pos = current
                        .iter()
                        .position(|row| row == expected)
                        .ok_or(STALE)?;
                    if expected.sql == sql {
                        false
                    } else {
                        let replacement = serde_json::to_vec(sql).map_err(|_| IO)?;
                        let row = &stored[pos];
                        let start = row.start + row.sql.start;
                        let end = row.start + row.sql.end;
                        if raw.get(start..end).is_none() {
                            return Err(INVALID.into());
                        }
                        raw.splice(start..end, replacement).for_each(drop);
                        write_original = true;
                        next[pos].sql = sql.into();
                        true
                    }
                }
                Mutation::SaveSettings {
                    expected,
                    prefix,
                    sql,
                    description,
                } => {
                    let pos = expected
                        .map(|expected| current.iter().position(|row| row == expected).ok_or(STALE))
                        .transpose()?;
                    if expected.map(|r| r.name.as_str()) != Some(prefix)
                        && current
                            .iter()
                            .enumerate()
                            .any(|(i, row)| Some(i) != pos && row.name.eq_ignore_ascii_case(prefix))
                    {
                        return Err(DUPLICATE.into());
                    }
                    let description = if description.is_empty() {
                        prefix
                    } else {
                        description
                    };
                    let metadata = datazen_ui_api::SnippetMetadata {
                        id: expected
                            .and_then(|row| row.metadata.as_ref())
                            .map(|m| m.id.clone())
                            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                        description: description.to_owned(),
                    };
                    let new = Snippet {
                        name: prefix.into(),
                        sql: sql.into(),
                        metadata: Some(metadata),
                    };
                    if expected == Some(&new) {
                        false
                    } else if let Some(pos) = pos {
                        let row = &stored[pos];
                        let mut replacements = vec![
                            (
                                row.name.clone(),
                                serde_json::to_vec(prefix).map_err(|_| IO)?,
                            ),
                            (row.sql.clone(), serde_json::to_vec(sql).map_err(|_| IO)?),
                        ];
                        let meta_bytes = serde_json::to_vec(&new.metadata).map_err(|_| IO)?;
                        if let Some(range) = row.metadata.as_ref() {
                            replacements.push((range.clone(), meta_bytes));
                        } else {
                            let mut member = b",\"datazenSnippetSettingsV1\":".to_vec();
                            member.extend(meta_bytes);
                            let at = row.bytes.len().checked_sub(1).ok_or(INVALID)?;
                            replacements.push((at..at, member));
                        }
                        replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
                        for (range, replacement) in replacements {
                            let absolute = (row.start + range.start)..(row.start + range.end);
                            if raw.get(absolute.clone()).is_none() {
                                return Err(INVALID.into());
                            }
                            raw.splice(absolute, replacement).for_each(drop);
                        }
                        write_original = true;
                        next[pos] = new;
                        true
                    } else {
                        let bytes = serde_json::to_vec(&SnippetRow::from(&new)).map_err(|_| IO)?;
                        stored.push(StoredRow {
                            start: 0,
                            bytes,
                            sql: 0..0,
                            name: 0..0,
                            metadata: None,
                        });
                        next.push(new);
                        true
                    }
                }
                Mutation::Delete { expected } => {
                    let pos = current
                        .iter()
                        .position(|row| row == expected)
                        .ok_or(STALE)?;
                    stored.remove(pos);
                    next.remove(pos);
                    true
                }
            };

            let latest_matches = || -> Result<bool, String> {
                let now = child(&dir, name)?
                    .as_ref()
                    .map(|file| file.metadata().map(|m| identity(&m)).map_err(|_| IO))
                    .transpose()?;
                Ok(now == before)
            };
            if !latest_matches()? {
                return Err(STALE.into());
            }
            if !changed {
                *self.state.lock().map_err(|_| IO)? = current.clone();
                return Ok((false, current));
            }
            let output_len = if write_original {
                raw.len()
            } else {
                stored
                    .iter()
                    .try_fold(2 + stored.len().saturating_sub(1), |len, row| {
                        len.checked_add(row.bytes.len())
                    })
                    .ok_or_else(|| BoundedRead::TooLarge.message())?
            };
            if output_len > STORE_LIMIT {
                return Err(BoundedRead::TooLarge.message());
            }

            // A previous crashed writer's regular leaf is never opened or
            // reclaimed. Exclusive random leaves can't obstruct future writes.
            let stage_name = format!(".snippets-stage-{}", uuid::Uuid::new_v4());
            let temp_name = Path::new(&stage_name);
            let mut staged = File::from(
                openat(
                    &dir,
                    temp_name,
                    OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC,
                    Mode::RUSR | Mode::WUSR,
                )
                .map_err(|_| IO)?,
            );
            let staged_identity = staged.metadata().map_err(|_| IO)?;
            let own_stage = || {
                child(&dir, temp_name)
                    .ok()
                    .flatten()
                    .and_then(|f| f.metadata().ok())
                    .is_some_and(|m| {
                        (m.dev(), m.ino()) == (staged_identity.dev(), staged_identity.ino())
                    })
            };
            let result = (|| -> Result<(), String> {
                if write_original {
                    staged.write_all(&raw).map_err(|_| IO)?;
                } else {
                    staged.write_all(b"[").map_err(|_| IO)?;
                    for (idx, row) in stored.iter().enumerate() {
                        if idx != 0 {
                            staged.write_all(b",").map_err(|_| IO)?;
                        }
                        staged.write_all(&row.bytes).map_err(|_| IO)?;
                    }
                    staged.write_all(b"]").map_err(|_| IO)?;
                }
                staged.flush().map_err(|_| IO)?;
                staged.sync_all().map_err(|_| IO)?;
                if !latest_matches()? {
                    return Err(STALE.into());
                }
                if !own_stage() {
                    return Err(IO.into());
                }
                renameat(&dir, temp_name, &dir, name).map_err(|_| IO)?;
                Ok(())
            })();
            if result.is_err() && own_stage() {
                let _ = unlinkat(&dir, temp_name, AtFlags::empty());
            }
            result?;
            // Commit succeeded; repair a poisoned local cache without
            // reporting a failed write after the durable replacement.
            *self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = next.clone();
            Ok((true, next))
        }
    }

    #[test]
    #[cfg(test)]
    fn settings_snippet_legacy_upgrade_preserves_opaque_members_and_rejects_stale_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        let raw = br#"[ { "name": "Old prefix", "sql": "SELECT 1;", "future": {"number": 1.250} }, {"name":"Other","sql":"SELECT 2;","opaque":42} ]"#;
        std::fs::write(&path, raw).unwrap();
        let store = FileSnippets::open(&path).unwrap();
        let legacy = store.list()[0].clone();
        let edit = |expected, prefix: &str, description: &str| Request::EditSettings {
            expected,
            prefix: prefix.into(),
            sql: "SELECT 3;".into(),
            description: description.into(),
        };
        assert_eq!(
            store.run_legacy_request(edit(legacy.clone(), "OTHER", "Collision")),
            Err(Error::Invalid)
        );
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        assert!(matches!(
            store.run_legacy_request(edit(legacy.clone(), "Renamed", "Genuine description")),
            Ok(Outcome::Applied(_))
        ));
        let updated = std::fs::read_to_string(&path).unwrap();
        assert!(updated.contains(r#""future": {"number": 1.250}"#));
        assert!(updated.contains(r#"{"name":"Other","sql":"SELECT 2;","opaque":42}"#));
        assert_eq!(
            store.run_legacy_request(edit(legacy, "Collision", "Stale")),
            Err(Error::Stale)
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), updated);
        let reopened = FileSnippets::open(&path).unwrap();
        let original = reopened.list()[0].clone();
        let stable_id = original.metadata.as_ref().unwrap().id.clone();
        assert_eq!(
            original.metadata.as_ref().unwrap().description,
            "Genuine description"
        );
        assert!(matches!(
            reopened.run_legacy_request(edit(original, "RenamedAgain", "Updated description")),
            Ok(Outcome::Applied(_))
        ));
        let now = reopened.list()[0].clone();
        assert_eq!(now.metadata.as_ref().unwrap().id, stable_id);
        assert_eq!(
            now.metadata.as_ref().unwrap().description,
            "Updated description"
        );
        assert!(matches!(
            reopened.run_legacy_request(Request::Delete { expected: now }),
            Ok(Outcome::Applied(_))
        ));
        assert_eq!(reopened.list()[0].name, "Other");
    }

    #[cfg(test)]
    #[test]
    fn cooperating_stores_merge_peers_and_reject_stale_semantic_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        std::fs::write(
            &path,
            br#"[{"name":"old","sql":"SELECT '${1:keep}';","future":{"safe":7}}]"#,
        )
        .unwrap();
        let first = FileSnippets::open(&path).unwrap();
        let second = FileSnippets::open(&path).unwrap();
        let opening = first.list()[0].clone();
        let before_cancel = std::fs::read(&path).unwrap();
        let cancelled = first.list()[0].clone(); // opening/retiring does not invoke a store mutation.
        assert_eq!(cancelled, opening);
        assert_eq!(std::fs::read(&path).unwrap(), before_cancel);
        assert!(!path.with_added_extension("lock").exists());

        second.save("peer", "SELECT 2;").unwrap();
        first.edit_expected(&opening, "SELECT 3;").unwrap();
        let saved = std::fs::read(&path).unwrap();
        let parsed: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            parsed,
            serde_json::json!([
                {"name": "old", "sql": "SELECT 3;", "future": {"safe": 7}},
                {"name": "peer", "sql": "SELECT 2;"},
            ])
        );
        assert_eq!(
            second.edit_expected(&opening, "SELECT 4;"),
            Err(STALE.into())
        );
        assert_eq!(second.delete_expected(&opening), Err(STALE.into()));
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert_eq!(second.refresh_latest().unwrap(), first.list());
        assert_eq!(
            second.delete_expected(&opening),
            Err(STALE.into()),
            "refresh cannot replace old review expectations"
        );
        let restarted = FileSnippets::open(&path).unwrap();
        assert_eq!(restarted.list(), first.list());

        let malformed = b"[not-json";
        std::fs::write(&path, malformed).unwrap();
        assert!(first.save("another", "SELECT 9;").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), malformed);
        assert_eq!(restarted.list(), first.list());
    }

    #[cfg(test)]
    #[test]
    fn busy_orphan_and_nested_duplicates_are_handled_without_neighbor_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        let orphan = dir.path().join(".snippets-stage-orphan");
        std::fs::write(&path, b"[]").unwrap();
        std::fs::write(&orphan, b"must remain").unwrap();
        let store = FileSnippets::open(&path).unwrap();
        let held = store.owned_lock().unwrap();
        assert_eq!(
            store.save("new", "SELECT 1;"),
            Err(Admission::Busy.message())
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
        drop(held);
        store.save("new", "SELECT 1;").unwrap();
        assert_eq!(std::fs::read(&orphan).unwrap(), b"must remain");
        let duplicate =
            br#"[{"name":"old","sql":"SELECT 1;","unknown":{"nested":[{"n":1,"n":2}]}}]"#;
        std::fs::write(&path, duplicate).unwrap();
        assert_eq!(store.save("other", "SELECT 2;"), Err(INVALID.into()));
        assert_eq!(std::fs::read(&path).unwrap(), duplicate.as_slice());
        assert_eq!(store.list()[0].name, "new");
        assert_eq!(store.refresh_latest(), Err(INVALID.into()));
    }
    #[cfg(test)]
    #[test]
    fn nested_unknown_numeric_lexemes_and_untouched_rows_survive_all_mutations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        let first = r#"{"unknown":{"big":18446744073709551617,"nest":[{"decimal":0.12345678901234567890123456789}]},"name":"owned","s\u0071l":"old"}"#;
        let sibling = r#"{ "sql":"original", "name":"peer", "other":[-18446744073709551617,{"escaped":"[,]\\\""}] }"#;
        std::fs::write(&path, format!("[\r\n{first},\r\n{sibling}\r\n]")).unwrap();
        let store = FileSnippets::open(&path).unwrap();
        let old = store.list()[0].clone();
        store.edit_expected(&old, "new").unwrap();
        let edited = first.replace(r#""s\u0071l":"old""#, r#""s\u0071l":"new""#);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("[\r\n{edited},\r\n{sibling}\r\n]")
        );
        let witness = format!("[{edited},{sibling}]");
        store.save("new row", "new sql").unwrap();
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .starts_with(&format!("[{edited},{sibling},")));
        let selected = store.list()[2].clone();
        store.delete_expected(&selected).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), witness);
        assert_eq!(FileSnippets::open(&path).unwrap().list()[1].sql, "original");
    }

    #[cfg(test)]
    #[test]
    fn exact_limit_is_readable_and_oversize_never_writes_or_updates_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        std::fs::write(&path, br#"[{"name":"initial","sql":"old"}]"#).unwrap();
        let store = FileSnippets::open(&path).unwrap();
        let mut limit = br#"[{"name":"peer","sql":"new"}]"#.to_vec();
        limit.resize(STORE_LIMIT, b' ');
        std::fs::write(&path, &limit).unwrap();
        assert_eq!(store.refresh_latest().unwrap()[0].name, "peer");
        let peer = store.list()[0].clone();
        assert_eq!(
            store.edit_expected(&peer, "longer"),
            Err(BoundedRead::TooLarge.message())
        );
        assert_eq!(std::fs::read(&path).unwrap(), limit);
        limit.push(b' ');
        std::fs::write(&path, &limit).unwrap();
        assert_eq!(store.refresh_latest(), Err(BoundedRead::TooLarge.message()));
        assert_eq!(
            store.save("other", "cannot write"),
            Err(BoundedRead::TooLarge.message())
        );
        assert_eq!(store.list(), [peer]);
        assert_eq!(std::fs::read(&path).unwrap(), limit);
        assert!(std::fs::read_dir(dir.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".snippets-stage-")
        }));
    }

    #[cfg(test)]
    #[test]
    fn worker_delivers_typed_outcomes_and_guarded_exact_inventory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("snippets.json");
        let store = FileSnippets::open(&path).unwrap();
        let row = Snippet {
            name: "saved".into(),
            sql: "SELECT 1;".into(),
            metadata: None,
        };
        assert_eq!(
            store.run_legacy_request(Request::Refresh),
            Ok(Outcome::Refreshed(vec![]))
        );
        assert_eq!(
            store.run_legacy_request(Request::Add {
                name: row.name.clone(),
                sql: row.sql.clone()
            }),
            Ok(Outcome::Applied(vec![row.clone()]))
        );
        let held = store.owned_lock().unwrap();
        assert_eq!(
            store.run_legacy_request(Request::Delete {
                expected: row.clone()
            }),
            Err(Error::Busy)
        );
        drop(held);
        assert_eq!(
            store.run_legacy_request(Request::Edit {
                expected: row.clone(),
                sql: row.sql.clone()
            }),
            Ok(Outcome::Unchanged(vec![row.clone()]))
        );
        let stale = Snippet {
            name: row.name.clone(),
            sql: "wrong revision".into(),
            metadata: None,
        };
        assert_eq!(
            store.run_legacy_request(Request::Delete { expected: stale }),
            Err(Error::Stale)
        );
        assert_eq!(
            store.run_legacy_request(Request::Delete { expected: row }),
            Ok(Outcome::Applied(vec![]))
        );
    }
}
