//! Bounded Linux-only read of one connection's Favorites from the existing root.
//! This snapshot is not an authority to rename/delete any filesystem entry.
//! Rows carry opaque identities, not paths, device/inode fields or foreign SQL.

use super::{is_safe_stem, parse_metadata_line, FileFavorites};
use datazen_ui_api::{FavoriteSpec, ToolbarFavoriteRow};
use rustix::fs::{open, openat, openat2, Dir, Mode, OFlags, ResolveFlags};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs::{File, Metadata},
    io::{BufRead, BufReader, Read},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Component, Path},
};

const DIR: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOATIME);
const DESCEND: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_XDEV)
    .union(ResolveFlags::NO_SYMLINKS);
const PIN: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const META_LIMIT: usize = 4 * 1024;
const BODY_LIMIT: usize = 256 * 1024;
const TOTAL_BODY: usize = 4 * 1024 * 1024;
const ENTRY_LIMIT: usize = 4096;
const DIR_LIMIT: usize = 128;
const DEPTH_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Unavailable,
    Invalid,
    Bounds,
    Changed,
    RootChanged,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    node: (u64, u64),
    len: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}
impl Stamp {
    fn of(m: &Metadata) -> Self {
        Self {
            node: (m.dev(), m.ino()),
            len: m.len(),
            mtime: (m.mtime(), m.mtime_nsec()),
            ctime: (m.ctime(), m.ctime_nsec()),
        }
    }
}

struct Scan<'a> {
    connection: &'a str,
    owner: u32,
    root: Stamp,
    entries: usize,
    dirs: usize,
    body: usize,
    ids: BTreeSet<String>,
    rows: Vec<ToolbarFavoriteRow>,
}

fn meta(file: &File) -> Result<Metadata, ReadError> {
    file.metadata().map_err(|_| ReadError::Unavailable)
}

fn opened_root(path: &Path) -> Result<File, ReadError> {
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(ReadError::Invalid);
    }
    // Never resolve a new user path. Traverse the configured root's ancestors
    // without following symlinks (ancestors need not be owned by this user).
    let traverse = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir =
        File::from(open("/", traverse, Mode::empty()).map_err(|_| ReadError::Unavailable)?);
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(ReadError::Invalid);
        };
        dir = File::from(
            openat(&dir, name, traverse, Mode::empty()).map_err(|_| ReadError::Unavailable)?,
        );
    }
    Ok(dir)
}

fn checked_dir(m: &Metadata, owner: u32, dev: u64) -> bool {
    m.is_dir() && m.uid() == owner && m.dev() == dev && m.mode() & 0o7022 == 0
}
fn checked_file(m: &Metadata, owner: u32, dev: u64) -> bool {
    m.is_file() && m.uid() == owner && m.dev() == dev && m.nlink() == 1 && m.mode() & 0o7022 == 0
}

fn scoped_open(dir: &File, name: &OsStr, flags: OFlags) -> Result<File, ReadError> {
    openat2(dir, name, flags, Mode::empty(), DESCEND)
        .map(File::from)
        .map_err(|err| match err {
            Errno::XDEV | Errno::LOOP | Errno::NOTDIR => ReadError::Invalid,
            Errno::NOENT | Errno::AGAIN => ReadError::Changed,
            _ => ReadError::Unavailable,
        })
}

fn pin(dir: &File, name: &OsStr) -> Result<File, ReadError> {
    scoped_open(dir, name, PIN)
}
fn unchanged(dir: &File, name: &OsStr, stamp: Stamp) -> Result<(), ReadError> {
    (Stamp::of(&meta(&pin(dir, name)?)?) == stamp)
        .then_some(())
        .ok_or(ReadError::Changed)
}

impl FileFavorites {
    pub(crate) fn toolbar_snapshot(
        &self,
        connection: &str,
    ) -> Result<([u8; 32], Vec<ToolbarFavoriteRow>), ReadError> {
        if connection.trim().is_empty() {
            return Err(ReadError::Invalid);
        }
        let anchored = opened_root(&self.root)?;
        let m = meta(&anchored)?;
        let owner = rustix::process::geteuid().as_raw();
        let root = Stamp::of(&m);
        if !checked_dir(&m, owner, root.node.0) {
            return Err(ReadError::Invalid);
        }
        let root_dir = File::from(
            openat(&anchored, ".", DIR, Mode::empty()).map_err(|_| ReadError::Unavailable)?,
        );
        if Stamp::of(&meta(&root_dir)?) != root {
            return Err(ReadError::Changed);
        }
        let mut scan = Scan {
            connection,
            owner,
            root,
            entries: ENTRY_LIMIT,
            dirs: DIR_LIMIT,
            body: TOTAL_BODY,
            ids: BTreeSet::new(),
            rows: Vec::new(),
        };
        scan.walk(&root_dir, 0)?;
        let current = opened_root(&self.root)
            .and_then(|directory| meta(&directory))
            .map_err(|_| ReadError::RootChanged)?;
        if Stamp::of(&current).node != root.node {
            return Err(ReadError::RootChanged);
        }
        if Stamp::of(&current) != root {
            return Err(ReadError::Changed);
        }
        let mut root_identity = Sha256::new();
        root_identity.update(b"datazen-toolbar-favorites-root-v1");
        root_identity.update(root.node.0.to_le_bytes());
        root_identity.update(root.node.1.to_le_bytes());
        scan.rows.sort_by(|a, b| b.favorite.id.cmp(&a.favorite.id));
        Ok((root_identity.finalize().into(), scan.rows))
    }
}

impl Scan<'_> {
    fn walk(&mut self, dir: &File, depth: usize) -> Result<(), ReadError> {
        if depth > DEPTH_LIMIT {
            return Err(ReadError::Bounds);
        }
        self.dirs = self.dirs.checked_sub(1).ok_or(ReadError::Bounds)?;
        let before = meta(dir)?;
        if !checked_dir(&before, self.owner, self.root.node.0) {
            return Err(ReadError::Invalid);
        }
        let stamp = Stamp::of(&before);
        for entry in Dir::read_from(dir).map_err(|_| ReadError::Unavailable)? {
            let entry = entry.map_err(|_| ReadError::Unavailable)?;
            let name = entry.file_name().to_str().map_err(|_| ReadError::Invalid)?;
            if name == "." || name == ".." {
                continue;
            }
            self.entries = self.entries.checked_sub(1).ok_or(ReadError::Bounds)?;
            if name.starts_with('.') {
                continue;
            } // Includes the trash.
            let name = OsStr::new(name);
            let pinned = pin(dir, name)?;
            let m = meta(&pinned)?;
            let observed = Stamp::of(&m);
            if m.file_type().is_symlink() {
                return Err(ReadError::Invalid);
            }
            if m.is_dir() {
                let child = scoped_open(dir, name, DIR)?;
                if Stamp::of(&meta(&child)?) != observed {
                    return Err(ReadError::Changed);
                }
                self.walk(&child, depth + 1)?;
                unchanged(dir, name, observed)?;
                continue;
            }
            let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".sql")) else {
                continue;
            };
            if !is_safe_stem(id) || !checked_file(&m, self.owner, self.root.node.0) {
                return Err(ReadError::Invalid);
            }
            self.read_leaf(&pinned, &m, id)?;
            unchanged(dir, name, observed)?;
        }
        if Stamp::of(&meta(dir)?) != stamp {
            return Err(ReadError::Changed);
        }
        Ok(())
    }

    fn read_leaf(&mut self, pinned: &File, m: &Metadata, id: &str) -> Result<(), ReadError> {
        let stamp = Stamp::of(m);
        let input = File::from(
            open(
                format!("/proc/self/fd/{}", pinned.as_raw_fd()),
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOATIME | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| ReadError::Unavailable)?,
        );
        if Stamp::of(&meta(&input)?) != stamp {
            return Err(ReadError::Changed);
        }
        let mut read = BufReader::with_capacity(512, input);
        let header = read_header(&mut read)?;
        if header.connection.as_deref() != Some(self.connection) {
            // No body allocation/read beyond bounded header probes and buffered read-ahead.
            return if Stamp::of(&meta(read.get_ref())?) == stamp {
                Ok(())
            } else {
                Err(ReadError::Changed)
            };
        }
        if !self.ids.insert(id.to_owned()) {
            return Err(ReadError::Invalid);
        }
        let mut body = header.first_body;
        let room = BODY_LIMIT
            .min(self.body)
            .checked_sub(body.len())
            .ok_or(ReadError::Bounds)?;
        (&mut read)
            .take(room as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|_| ReadError::Unavailable)?;
        if body.len() > BODY_LIMIT.min(self.body) {
            return Err(ReadError::Bounds);
        }
        if Stamp::of(&meta(read.get_ref())?) != stamp {
            return Err(ReadError::Changed);
        }
        self.body -= body.len();
        let mut version = Sha256::new();
        version.update(&header.metadata);
        version.update(&body);
        let mut artifact = Sha256::new();
        for value in [
            self.root.node.0,
            self.root.node.1,
            stamp.node.0,
            stamp.node.1,
        ] {
            artifact.update(value.to_le_bytes());
        }
        artifact.update(id.as_bytes());
        self.rows.push(ToolbarFavoriteRow {
            favorite: FavoriteSpec {
                id: id.to_owned(),
                connection: self.connection.to_owned(),
                title: header
                    .title
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| id.to_owned()),
                sql: String::from_utf8(body).map_err(|_| ReadError::Invalid)?,
            },
            artifact: artifact.finalize().into(),
            version: version.finalize().into(),
        });
        Ok(())
    }
}

#[derive(Default)]
struct Header {
    connection: Option<String>,
    title: Option<String>,
    metadata: Vec<u8>,
    first_body: Vec<u8>,
}
fn read_header(read: &mut impl BufRead) -> Result<Header, ReadError> {
    let mut out = Header::default();
    let mut first = true;
    loop {
        let probe = read.fill_buf().map_err(|_| ReadError::Unavailable)?;
        if probe.is_empty() || !(probe.starts_with(b"-") || first && probe.starts_with(&[0xef])) {
            break;
        }
        let mut line = Vec::new();
        let room = META_LIMIT - out.metadata.len();
        (&mut *read)
            .take(room as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| ReadError::Unavailable)?;
        if line.len() > room {
            return Err(ReadError::Bounds);
        }
        let text = std::str::from_utf8(&line).map_err(|_| ReadError::Invalid)?;
        let source = if first {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        } else {
            text
        };
        match parse_metadata_line(source) {
            Some((key, value)) => {
                match key.as_str() {
                    "connectionId" => out.connection = Some(value),
                    "title" => out.title = Some(value),
                    _ => (),
                }
                out.metadata.extend_from_slice(&line);
            }
            None => {
                out.first_body.extend_from_slice(source.as_bytes());
                break;
            }
        }
        first = false;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn metadata_probe_matches_existing_bom_crlf_and_last_field_behavior() {
        let bytes =
            "\u{feff}-- connectionId: other\r\n-- connectionId: own\r\n-- title: Test\r\nSELECT 1;";
        let mut cursor = Cursor::new(bytes.as_bytes());
        let header = read_header(&mut cursor).unwrap();
        assert_eq!(header.connection.as_deref(), Some("own"));
        assert_eq!(header.title.as_deref(), Some("Test"));
        assert_eq!(cursor.fill_buf().unwrap(), b"SELECT 1;");
    }

    #[test]
    fn invalid_utf8_in_a_foreign_body_is_not_read_as_a_string() {
        let mut cursor = Cursor::new(&b"-- connectionId: another\n\xff\xff"[..]);
        let header = read_header(&mut cursor).unwrap();
        assert_eq!(header.connection.as_deref(), Some("another"));
        assert_eq!(cursor.fill_buf().unwrap(), b"\xff\xff");
    }

    #[test]
    fn rejects_oversized_metadata_without_reading_the_whole_stream() {
        let mut bytes = b"-- title: ".to_vec();
        bytes.resize(META_LIMIT * 3, b'a');
        let mut cursor = Cursor::new(bytes);
        assert!(matches!(read_header(&mut cursor), Err(ReadError::Bounds)));
        assert_eq!(cursor.position(), META_LIMIT as u64 + 1);
    }

    #[test]
    fn wire_rows_keep_the_scoped_favorite_and_opaque_identities() {
        let root = tempfile::tempdir().unwrap();
        let store = FileFavorites::open(root.path()).unwrap();
        let id = store.add("local", "Saved query", "SELECT 1").unwrap();
        store.add("other", "Other query", "SELECT 2").unwrap();
        let (root_id, rows) = store.toolbar_snapshot("local").unwrap();
        assert_eq!(rows.len(), 1);
        let expected = store.list().into_iter().find(|row| row.id == id).unwrap();
        assert_eq!(rows[0].favorite, expected);
        assert_ne!(rows[0].artifact, [0; 32]);
        assert_ne!(rows[0].version, [0; 32]);
        let (same_root, same_rows) = store.toolbar_snapshot("local").unwrap();
        assert_eq!(root_id, same_root);
        assert!(same_rows == rows);
        store.rename(&id, "Renamed query").unwrap();
        let (_, changed) = store.toolbar_snapshot("local").unwrap();
        assert_eq!(changed[0].favorite.title, "Renamed query");
        assert_eq!(changed[0].favorite.sql, rows[0].favorite.sql);
        assert_ne!(changed[0].version, rows[0].version);
        assert!(store.toolbar_snapshot("missing").unwrap().1.is_empty());
    }
}
