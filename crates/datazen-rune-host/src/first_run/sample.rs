//! Standalone SQLite artifact writer for a future admitted onboarding action.
//! The journey must create and own the directory before invoking this helper.
//! This helper neither admits profiles nor creates connections/settings.

use std::{fs::{self, File}, io, os::{fd::AsRawFd, unix::fs::MetadataExt}, path::{Path, PathBuf}};

const NAME: &str = "playground.db";
const SEED: &str = "
CREATE TABLE demo_sales (region TEXT, amount REAL, quarter TEXT);
INSERT INTO demo_sales VALUES
('East',1200,'Q1'),('East',950,'Q2'),
('North',800,'Q1'),('North',1100,'Q2'),
('South',650,'Q1'),('South',900,'Q2'),
('West',750,'Q1'),('West',950,'Q2');";

/// The directory descriptor must have been opened by the caller while acquiring
/// ownership of a fresh private staging directory. Refuse a moved directory,
/// symlink path, relative path, or any competing/preexisting artifact.
pub(super) fn initialize(owned_dir: &File, absolute_dir: &Path) -> io::Result<PathBuf> {
    let refused = || io::Error::other("Sample staging directory changed");
    let owner = owned_dir.metadata()?;
    let verify = || {
        if !absolute_dir.is_absolute() || fs::canonicalize(absolute_dir)? != absolute_dir {
            return Err(refused());
        }
        let current = fs::symlink_metadata(absolute_dir)?;
        if !owner.is_dir() || !current.is_dir() || (current.dev(), current.ino()) != (owner.dev(), owner.ino()) {
            return Err(refused());
        }
        Ok(())
    };
    verify()?;
    let pinned = PathBuf::from(format!("/proc/self/fd/{}", owned_dir.as_raw_fd()));
    match fs::symlink_metadata(pinned.join(NAME)) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
        Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Sample already exists")),
    }
    let tmp = tempfile::NamedTempFile::new_in(&pinned)?;
    let canonical_tmp = fs::canonicalize(tmp.path())?;
    if canonical_tmp.parent() != Some(absolute_dir) { return Err(refused()); }
    verify()?;
    let sql_error = |_| io::Error::other("Could not initialize the sample database");
    {
        let mut connection = rusqlite::Connection::open_with_flags(
            &canonical_tmp,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ).map_err(sql_error)?;
        connection.busy_timeout(std::time::Duration::ZERO).map_err(sql_error)?;
        connection.pragma_update(None, "journal_mode", "MEMORY").map_err(sql_error)?;
        let transaction = connection.transaction().map_err(sql_error)?;
        transaction.execute_batch(SEED).map_err(sql_error)?;
        transaction.commit().map_err(sql_error)?;
        connection.close().map_err(|(_, err)| sql_error(err))?;
    }
    tmp.as_file().sync_all()?;
    verify()?;
    tmp.persist_noclobber(pinned.join(NAME)).map_err(|err| err.error)?;
    Ok(absolute_dir.join(NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builds_the_exact_react_fixture_and_does_not_overwrite() {
        let folder = tempfile::tempdir().unwrap();
        let owner = File::open(folder.path()).unwrap();
        let file = initialize(&owner, folder.path()).unwrap();
        let before = fs::read(&file).unwrap();
        let connection = rusqlite::Connection::open_with_flags(&file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut query = connection.prepare("SELECT region, amount, quarter FROM demo_sales ORDER BY region, quarter").unwrap();
        let rows = query.query_map([], |row| Ok((row.get::<_,String>(0)?, row.get::<_,f64>(1)?, row.get::<_,String>(2)?)))
            .unwrap().collect::<Result<Vec<_>,_>>().unwrap();
        assert_eq!(rows.iter().map(|(a,b,c)| (a.as_str(),*b,c.as_str())).collect::<Vec<_>>(), [
            ("East",1200.0,"Q1"),("East",950.0,"Q2"),("North",800.0,"Q1"),("North",1100.0,"Q2"),
            ("South",650.0,"Q1"),("South",900.0,"Q2"),("West",750.0,"Q1"),("West",950.0,"Q2"),
        ]);
        assert_eq!(initialize(&owner, folder.path()).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(file).unwrap(), before);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn refuses_relative_symlink_replaced_and_preexisting_destinations() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("root");
        fs::create_dir(&root).unwrap();
        let alias = folder.path().join("alias");
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        let owner = File::open(&root).unwrap();
        assert!(initialize(&owner, Path::new("root")).is_err());
        assert!(initialize(&owner, &alias).is_err());
        let target = root.join(NAME);
        std::os::unix::fs::symlink("absent", &target).unwrap();
        assert!(initialize(&owner, &root).is_err());
        assert!(target.is_symlink());
        fs::rename(&root, folder.path().join("original")).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(initialize(&owner, &root).is_err());
        assert!(fs::read_dir(root).unwrap().next().is_none());
    }
}
