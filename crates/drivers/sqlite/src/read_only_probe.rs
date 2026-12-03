//! Test an existing SQLite file without journal recovery, creation, or writes.
use std::{fmt, path::{Path, PathBuf}};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingSqliteReadOnlyProbe {
    pub canonical_path: PathBuf,
    /// An opaque identity of the observed file revision. Compare for equality only.
    pub file_identity: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExistingSqliteReadOnlyProbeError {
    InvalidPath,
    Missing,
    UnsupportedPlatform,
    NotRegularFile,
    UnsafeJournalState,
    InvalidDatabase,
    Changed,
    Unavailable,
    Timeout,
}

impl fmt::Display for ExistingSqliteReadOnlyProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "Choose a literal absolute SQLite file path.",
            Self::Missing => "The selected SQLite file does not exist.",
            Self::UnsupportedPlatform => "Read-only SQLite file validation is unavailable on this platform.",
            Self::NotRegularFile => "Choose a regular SQLite file, not a link or directory.",
            Self::UnsafeJournalState => "SQLite file validation requires a closed database in rollback journal mode with no journal sidecars.",
            Self::InvalidDatabase => "The selected file is not a readable SQLite database.",
            Self::Changed => "The selected database changed during validation. Select and test it again.",
            Self::Unavailable => "The selected SQLite file could not be read.",
            Self::Timeout => "SQLite file validation timed out.",
        })
    }
}

impl std::error::Error for ExistingSqliteReadOnlyProbeError {}

/// Validate a literal, existing file using a bounded, read-only SQLite open.
/// Requires a Tokio runtime. The result describes one observed file revision,
/// not permission or a guarantee for a later database open.
pub async fn probe_existing_read_only(
    path: &Path,
) -> Result<ExistingSqliteReadOnlyProbe, ExistingSqliteReadOnlyProbeError> {
    #[cfg(unix)]
    return unix::probe(path).await;
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(ExistingSqliteReadOnlyProbeError::UnsupportedPlatform)
    }
}

#[cfg(unix)]
mod unix {
    use super::{ExistingSqliteReadOnlyProbe as Receipt, ExistingSqliteReadOnlyProbeError as Error};
    use sqlx::{ConnectOptions, Connection, sqlite::SqliteConnectOptions};
    use std::{
        fs::{self, File, Metadata},
        io::{self, Read},
        os::unix::fs::MetadataExt,
        path::{Path, PathBuf},
        time::Duration,
    };
    use tokio::time::{Instant, timeout_at};

    const TIMEOUT: Duration = Duration::from_secs(3);
    const HEADER_MAGIC: &[u8] = b"SQLite format 3\0";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Revision {
        dev: u64,
        ino: u64,
        len: u64,
        mtime: (i64, i64),
        ctime: (i64, i64),
    }

    impl Revision {
        fn from_regular(metadata: Metadata) -> Result<Self, Error> {
            if !metadata.is_file() {
                return Err(Error::NotRegularFile);
            }
            Ok(Self {
                dev: metadata.dev(),
                ino: metadata.ino(),
                len: metadata.len(),
                mtime: (metadata.mtime(), metadata.mtime_nsec()),
                ctime: (metadata.ctime(), metadata.ctime_nsec()),
            })
        }

        fn token(self) -> String {
            format!("{}:{}:{}:{}:{}:{}:{}", self.dev, self.ino, self.len,
                self.mtime.0, self.mtime.1, self.ctime.0, self.ctime.1)
        }
    }

    struct Inspection {
        canonical: PathBuf,
        file: File,
        revision: Revision,
        header: [u8; 100],
    }

    fn io_error(err: io::Error) -> Error {
        if err.kind() == io::ErrorKind::NotFound {
            Error::Missing
        } else {
            Error::Unavailable
        }
    }

    fn require_literal(path: &Path) -> Result<(), Error> {
        // The later connection path also consumes the accepted filename.
        // Do not turn user input into a SQLite URI or accept lossy filenames.
        if !path.is_absolute()
            || !path.to_str().is_some_and(|value| !value.contains(['\0', '?', '#', '%']))
        {
            return Err(Error::InvalidPath);
        }
        Ok(())
    }

    fn no_sidecars(canonical: &Path) -> Result<(), Error> {
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = canonical.as_os_str().to_owned();
            sidecar.push(suffix);
            match fs::symlink_metadata(sidecar) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Ok(_) => return Err(Error::UnsafeJournalState),
                Err(_) => return Err(Error::Unavailable),
            }
        }
        Ok(())
    }

    fn read_header(mut file: &File) -> Result<[u8; 100], Error> {
        let mut header = [0; 100];
        file.read_exact(&mut header).map_err(|err| {
            if err.kind() == io::ErrorKind::UnexpectedEof { Error::InvalidDatabase }
            else { Error::Unavailable }
        })?;
        if !header.starts_with(HEADER_MAGIC) {
            return Err(Error::InvalidDatabase);
        }
        if (header[18], header[19]) != (1, 1) {
            return Err(Error::UnsafeJournalState);
        }
        Ok(header)
    }

    impl Inspection {
        fn new(path: &Path) -> Result<Self, Error> {
            require_literal(path)?;
            let selected = Revision::from_regular(fs::symlink_metadata(path).map_err(io_error)?)?;
            let canonical = fs::canonicalize(path).map_err(io_error)?;
            require_literal(&canonical)?;
            no_sidecars(&canonical)?;
            let file = File::open(&canonical).map_err(io_error)?;
            let revision = Revision::from_regular(file.metadata().map_err(io_error)?)?;
            if revision != selected {
                return Err(Error::Changed);
            }
            let header = read_header(&file)?;
            let inspection = Self { canonical, file, revision, header };
            inspection.recheck(path)?;
            Ok(inspection)
        }

        fn recheck(&self, requested: &Path) -> Result<(), Error> {
            no_sidecars(&self.canonical)?;
            let requested_meta = fs::symlink_metadata(requested).map_err(|_| Error::Changed)?;
            let resolved_meta = fs::symlink_metadata(&self.canonical).map_err(|_| Error::Changed)?;
            if fs::canonicalize(requested).map_err(|_| Error::Changed)? != self.canonical
                || Revision::from_regular(requested_meta).map_err(|_| Error::Changed)? != self.revision
                || Revision::from_regular(resolved_meta).map_err(|_| Error::Changed)? != self.revision
                || Revision::from_regular(self.file.metadata().map_err(io_error)?)? != self.revision
            {
                return Err(Error::Changed);
            }
            use std::os::unix::fs::FileExt;
            let mut header = [0; 100];
            self.file.read_exact_at(&mut header, 0).map_err(|_| Error::Changed)?;
            if header != self.header {
                return Err(Error::Changed);
            }
            no_sidecars(&self.canonical)
        }
    }

    #[cfg(test)]
    #[test]
    fn manual_sqlite_probe_guard_rejects_replacement_between_checks() {
        let root = std::env::temp_dir().join(format!("sqlite-probe-replaced-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let path = root.join("selected.sqlite");
        let replacement = root.join("replacement.sqlite");
        // Inspection only needs the header; genuine SQLite engine reads are
        // exercised by the end-to-end probe tests on initialized files.
        let mut header = [0; 100];
        header[..16].copy_from_slice(HEADER_MAGIC);
        header[18] = 1;
        header[19] = 1;
        fs::write(&path, header).unwrap();
        fs::write(&replacement, header).unwrap();
        let pinned = Inspection::new(&path).unwrap();
        fs::rename(replacement, &path).unwrap();
        assert_eq!(pinned.recheck(&path), Err(Error::Changed));
        assert_eq!(fs::read(path).unwrap(), header);
        fs::remove_dir_all(root).unwrap();
    }

    pub(super) async fn probe(path: &Path) -> Result<Receipt, Error> {
        let deadline = Instant::now() + TIMEOUT;
        let requested = path.to_owned();
        let inspection = timeout_at(deadline, tokio::task::spawn_blocking({
            let requested = requested.clone();
            move || Inspection::new(&requested)
        })).await.map_err(|_| Error::Timeout)?.map_err(|_| Error::Unavailable)??;

        let options = SqliteConnectOptions::new()
            .filename(&inspection.canonical)
            .read_only(true)
            .create_if_missing(false)
            .immutable(true)
            .busy_timeout(Duration::ZERO)
            .pragma("trusted_schema", "OFF")
            .pragma("query_only", "ON");
        // Immutable opens do not perform locking or recovery or create -shm.
        // Do not trust an immutable read without both before/after checks.
        let sql = async {
            let mut conn = options.connect().await.map_err(|_| Error::InvalidDatabase)?;
            conn.lock_handle().await.map_err(|_| Error::Unavailable)?
                .set_progress_handler(1_000, move || Instant::now() < deadline);
            // Read the real catalog on the disposable handle. Never query a
            // declared view or load a module/function named by user input.
            sqlx::query("SELECT rootpage FROM main.sqlite_schema LIMIT 1")
                .fetch_optional(&mut conn).await.map_err(|_| Error::InvalidDatabase)?;
            conn.close().await.map_err(|_| Error::Unavailable)
        };
        timeout_at(deadline, sql).await.map_err(|_| Error::Timeout)??;
        timeout_at(deadline, tokio::task::spawn_blocking(move || {
            inspection.recheck(&requested)?;
            Ok(Receipt { file_identity: inspection.revision.token(), canonical_path: inspection.canonical })
        })).await.map_err(|_| Error::Timeout)?.map_err(|_| Error::Unavailable)?
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{ExistingSqliteReadOnlyProbeError as Error, probe_existing_read_only};
    use sqlx::{ConnectOptions, Connection, sqlite::SqliteConnectOptions};
    use std::{fs, os::unix::fs::symlink, path::{Path, PathBuf}};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("sqlite-probe-{}", uuid::Uuid::new_v4()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }

        fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
            let mut entries: Vec<_> = fs::read_dir(&self.0).unwrap().map(|entry| {
                let entry = entry.unwrap();
                let body = if entry.file_type().unwrap().is_symlink() {
                    fs::read_link(entry.path()).unwrap().to_string_lossy().as_bytes().to_vec()
                } else {
                    fs::read(entry.path()).unwrap()
                };
                (entry.file_name().into_string().unwrap(), body)
            }).collect();
            entries.sort();
            entries
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    async fn seed(path: &Path, wal: bool) {
        let mut conn = SqliteConnectOptions::new().filename(path).create_if_missing(true)
            .connect().await.unwrap();
        if wal {
            sqlx::query("PRAGMA journal_mode=WAL").execute(&mut conn).await.unwrap();
        }
        sqlx::query("CREATE TABLE probe_fixture (id INTEGER PRIMARY KEY)")
            .execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
    }

    #[tokio::test]
    async fn manual_sqlite_probe_reports_one_stable_revision_without_writes() {
        let fixture = Fixture::new();
        let path = fixture.0.join("seed 例.sqlite");
        seed(&path, false).await;
        let original = fixture.snapshot();
        let first = probe_existing_read_only(&path).await.unwrap();
        assert_eq!(first.canonical_path, fs::canonicalize(&path).unwrap());
        assert_eq!(probe_existing_read_only(&path).await.unwrap(), first);
        assert_eq!(fixture.snapshot(), original);

        let replacement = fixture.0.join("replacement.sqlite");
        seed(&replacement, false).await;
        fs::rename(replacement, &path).unwrap();
        let before = fixture.snapshot();
        assert_ne!(probe_existing_read_only(&path).await.unwrap().file_identity, first.file_identity);
        assert_eq!(fixture.snapshot(), before);
    }

    #[tokio::test]
    async fn manual_sqlite_probe_refuses_invalid_missing_ambiguous_or_linked_files() {
        let fixture = Fixture::new();
        let corrupt = fixture.0.join("corrupt.sqlite");
        fs::write(&corrupt, [0; 100]).unwrap();
        let forged_header = fixture.0.join("forged_header.sqlite");
        let mut unusable = [0_u8; 100];
        unusable[..16].copy_from_slice(b"SQLite format 3\0");
        unusable[18] = 1;
        unusable[19] = 1;
        fs::write(&forged_header, unusable).unwrap();
        let source = fixture.0.join("known.sqlite");
        seed(&source, false).await;
        let alias = fixture.0.join("alias.sqlite");
        symlink(&source, &alias).unwrap();
        let before = fixture.snapshot();
        for (path, error) in [
            (fixture.0.join("missing.sqlite"), Error::Missing),
            (fixture.0.join("source.sqlite?mode=rwc"), Error::InvalidPath),
            (PathBuf::from("file:/data.sqlite"), Error::InvalidPath),
            (alias, Error::NotRegularFile),
            (fixture.0.clone(), Error::NotRegularFile),
            (corrupt, Error::InvalidDatabase),
            (forged_header, Error::InvalidDatabase),
        ] {
            assert_eq!(probe_existing_read_only(&path).await, Err(error), "{path:?}");
        }
        assert_eq!(fixture.snapshot(), before);
    }

    #[tokio::test]
    async fn manual_sqlite_probe_refuses_wal_mode_and_all_sidecars_without_touching_them() {
        let fixture = Fixture::new();
        let rollback = fixture.0.join("clean.sqlite");
        let wal = fixture.0.join("wal.sqlite");
        seed(&rollback, false).await;
        seed(&wal, true).await;
        let before = fixture.snapshot();
        assert_eq!(probe_existing_read_only(&wal).await, Err(Error::UnsafeJournalState));
        assert_eq!(fixture.snapshot(), before);
        for suffix in ["-journal", "-wal", "-shm"] {
            let sidecar = fixture.0.join(format!("clean.sqlite{suffix}"));
            fs::write(&sidecar, b"synthetic stale sidecar").unwrap();
            let before = fixture.snapshot();
            assert_eq!(probe_existing_read_only(&rollback).await, Err(Error::UnsafeJournalState));
            assert_eq!(fixture.snapshot(), before);
            fs::remove_file(sidecar).unwrap();
        }
    }
}
