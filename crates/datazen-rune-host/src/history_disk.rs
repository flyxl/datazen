//! Anchored Unix history file access shared by query and workflow journals.
//! The two repositories own record validation, locking, and cache publication.
//! Rows retain their exact JSON bytes, including fields unknown to this host.
use rustix::{
    fs::{open, openat, renameat, unlinkat, AtFlags, Mode, OFlags},
    io::Errno,
};
use std::{
    fs::{File, Metadata},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

pub(crate) struct HistoryFile<E> {
    pub limit: usize,
    pub allow_blank: bool,
    pub stage_prefix: &'static str,
    pub io: fn() -> E,
    pub invalid: fn() -> E,
    pub large: fn() -> E,
    pub stale: fn() -> E,
}

pub(crate) type Revision = (u64, u64, i64, i64, i64, i64, u64);

pub(crate) fn revision(m: &Metadata) -> Revision {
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

/// This scanner indexes ranges only in already serde-validated JSON, never
/// interpreting/narrowing an unknown field's value or rewriting its bytes.
pub(crate) struct SpanReader<'a, E> {
    invalid: fn() -> E,
    bytes: &'a [u8],
    at: usize,
}

impl<E> SpanReader<'_, E> {
    pub(crate) fn offset(&self) -> usize {
        self.at
    }
    pub(crate) fn peek(&mut self) -> Option<u8> {
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    pub(crate) fn take(&mut self, wanted: u8) -> Result<(), E> {
        if self.peek() != Some(wanted) {
            return Err((self.invalid)());
        }
        self.at += 1;
        Ok(())
    }

    pub(crate) fn string(&mut self) -> Result<std::ops::Range<usize>, E> {
        self.peek();
        let start = self.at;
        self.take(b'"')?;
        while let Some(byte) = self.bytes.get(self.at).copied() {
            self.at += 1;
            if byte == b'"' {
                return Ok(start..self.at);
            }
            if byte == 92 {
                self.bytes.get(self.at).ok_or_else(self.invalid)?;
                self.at += 1;
            }
        }
        Err((self.invalid)())
    }

    pub(crate) fn value(&mut self) -> Result<std::ops::Range<usize>, E> {
        let first = self.peek().ok_or_else(self.invalid)?;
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
                        nesting = nesting.checked_sub(1).ok_or_else(self.invalid)?;
                        if nesting == 0 {
                            self.at += 1;
                            return Ok(start..self.at);
                        }
                    }
                    _ => {}
                }
                self.at += 1;
            }
            return Err((self.invalid)());
        }
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(*b, b',' | b']' | b'}'))
        {
            self.at += 1;
        }
        if start == self.at {
            return Err((self.invalid)());
        }
        Ok(start..self.at)
    }
}

impl<E> HistoryFile<E> {
    pub(crate) fn scan<'a>(&self, bytes: &'a [u8]) -> SpanReader<'a, E> {
        SpanReader {
            bytes,
            at: 0,
            invalid: self.invalid,
        }
    }
    pub(crate) fn metadata(&self, f: &File) -> Result<Metadata, E> {
        f.metadata().map_err(|_| (self.io)())
    }

    pub(crate) fn directory(&self, path: &Path) -> Result<Option<File>, E> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        match open(
            parent,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => {
                let file = File::from(fd);
                if self.metadata(&file)?.mode() & 0o022 != 0 {
                    return Err((self.io)());
                }
                Ok(Some(file))
            }
            Err(Errno::NOENT) => Ok(None),
            Err(_) => Err((self.io)()),
        }
    }

    pub(crate) fn child(&self, dir: &File, name: &Path) -> Result<Option<File>, E> {
        match openat(
            dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => {
                let f = File::from(fd);
                let m = self.metadata(&f)?;
                if !m.is_file()
                    || m.nlink() != 1
                    || m.uid() != self.metadata(dir)?.uid()
                    || m.mode() & 0o022 != 0
                {
                    return Err((self.io)());
                }
                Ok(Some(f))
            }
            Err(Errno::NOENT) => Ok(None),
            Err(_) => Err((self.io)()),
        }
    }

    pub(crate) fn named<'a>(&self, path: &'a Path) -> Result<&'a Path, E> {
        path.file_name().map(Path::new).ok_or_else(self.io)
    }

    pub(crate) fn exact(&self, dir: &File, name: &Path, before: Option<Revision>) -> Result<(), E> {
        let current = self
            .child(dir, name)?
            .as_ref()
            .map(|f| self.metadata(f).map(|m| revision(&m)))
            .transpose()?;
        if current == before {
            Ok(())
        } else {
            Err((self.stale)())
        }
    }

    pub(crate) fn same_parent(&self, expected: &File, actual: &File) -> Result<(), E> {
        let (expected, actual) = (self.metadata(expected)?, self.metadata(actual)?);
        if (expected.dev(), expected.ino()) == (actual.dev(), actual.ino()) {
            Ok(())
        } else {
            Err((self.stale)())
        }
    }

    pub(crate) fn current_parent(&self, path: &Path, expected: &File) -> Result<(), E> {
        self.same_parent(expected, &self.directory(path)?.ok_or_else(self.stale)?)
    }

    pub(crate) fn read_rows<T: serde::de::DeserializeOwned, R>(
        &self,
        source: &File,
        id: impl Fn(&T) -> &str,
        decode: impl Fn(T, Vec<u8>) -> Result<R, E>,
    ) -> Result<(Revision, Vec<R>), E> {
        let before = revision(&self.metadata(source)?);
        if before.6 > self.limit as u64 {
            return Err((self.large)());
        }
        let mut raw = Vec::new();
        source
            .take(self.limit as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(|_| (self.io)())?;
        if raw.len() > self.limit {
            return Err((self.large)());
        }
        if before != revision(&self.metadata(source)?) || before.6 != raw.len() as u64 {
            return Err((self.stale)());
        }
        if self.allow_blank && raw.iter().all(u8::is_ascii_whitespace) {
            return Ok((before, Vec::new()));
        }
        let entries: Vec<T> = serde_json::from_slice(&raw).map_err(|_| (self.invalid)())?;
        let mut ids = std::collections::HashSet::new();
        let mut scanner = self.scan(&raw);
        scanner.take(b'[')?;
        let mut rows = Vec::with_capacity(entries.len());
        for (index, entry) in entries.into_iter().enumerate() {
            if id(&entry).is_empty() || !ids.insert(id(&entry).to_owned()) {
                return Err((self.invalid)());
            }
            if index != 0 {
                scanner.take(b',')?;
            }
            let range = scanner.value()?;
            rows.push(decode(entry, raw[range].to_vec())?);
        }
        scanner.take(b']')?;
        if scanner.peek().is_some() {
            return Err((self.invalid)());
        }
        Ok((before, rows))
    }

    /// Final freshness and ownership checks run under the caller's sidecar lock.
    /// The authorization guard must span the rename.
    pub(crate) fn replace<'a, A>(
        &self,
        path: &Path,
        dir: &File,
        before: Option<Revision>,
        rows: impl ExactSizeIterator<Item = &'a [u8]> + Clone,
        before_commit: impl FnOnce() -> Result<A, E>,
    ) -> Result<(), E> {
        let name = self.named(path)?;
        let len = rows
            .clone()
            .try_fold(2 + rows.len().saturating_sub(1), |n, row| {
                n.checked_add(row.len())
            })
            .ok_or_else(self.large)?;
        if len > self.limit {
            return Err((self.large)());
        }
        let leaf = format!("{}{}", self.stage_prefix, uuid::Uuid::new_v4());
        let stage = Path::new(&leaf);
        let mut staged = File::from(
            openat(
                dir,
                stage,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| (self.io)())?,
        );
        let m = self.metadata(&staged)?;
        let owns_stage = || {
            self.child(dir, stage)
                .ok()
                .flatten()
                .and_then(|f| f.metadata().ok())
                .is_some_and(|got| (got.dev(), got.ino()) == (m.dev(), m.ino()))
        };
        let commit = (|| {
            staged.write_all(b"[").map_err(|_| (self.io)())?;
            for (i, row) in rows.enumerate() {
                if i != 0 {
                    staged.write_all(b",").map_err(|_| (self.io)())?;
                }
                staged.write_all(row).map_err(|_| (self.io)())?;
            }
            staged.write_all(b"]").map_err(|_| (self.io)())?;
            staged.sync_all().map_err(|_| (self.io)())?;
            self.exact(dir, name, before)?;
            if !owns_stage() {
                return Err((self.stale)());
            }
            self.current_parent(path, dir)?;
            let authorization = before_commit()?;
            let renamed = renameat(dir, stage, dir, name).map_err(|_| (self.io)());
            drop(authorization);
            renamed
        })();
        if commit.is_err() && owns_stage() {
            let _ = unlinkat(dir, stage, AtFlags::empty());
        }
        commit
    }
}
