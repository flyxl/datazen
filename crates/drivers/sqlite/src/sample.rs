//! Seed the bundled demo only in a private empty file staged by the caller.
//! The caller owns verification and publication of the containing directory.
use rusqlite::{Connection, OpenFlags};
use std::{io, path::Path, time::Duration};

const SEED: &str = "
CREATE TABLE demo_sales (region TEXT, amount REAL, quarter TEXT);
INSERT INTO demo_sales VALUES
('East',1200,'Q1'),('East',950,'Q2'),
('North',800,'Q1'),('North',1100,'Q2'),
('South',650,'Q1'),('South',900,'Q2'),
('West',750,'Q1'),('West',950,'Q2');";

pub fn seed_sample_file(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if !path.is_absolute() || !metadata.is_file() || metadata.len() != 0 {
        return Err(io::Error::other("Expected an empty sample file"));
    }
    write_sample(path).map_err(|_| io::Error::other("Could not initialize the sample database"))
}

fn write_sample(path: &Path) -> rusqlite::Result<()> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(Duration::ZERO)?;
    connection.pragma_update(None, "journal_mode", "MEMORY")?;
    let transaction = connection.transaction()?;
    transaction.execute_batch(SEED)?;
    transaction.commit()?;
    connection.close().map_err(|(_, error)| error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_a_staged_file_and_never_reseeds_existing_data() {
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("sample-{}.db", uuid::Uuid::new_v4()));
        assert!(seed_sample_file(&path).is_err());
        assert!(!path.exists());
        std::fs::File::create_new(&path).unwrap();
        #[cfg(unix)]
        {
            let link = path.with_extension("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(seed_sample_file(&link).is_err());
            std::fs::remove_file(link).unwrap();
            assert_eq!(path.metadata().unwrap().len(), 0);
        }
        seed_sample_file(&path).unwrap();
        let seeded = std::fs::read(&path).unwrap();
        assert!(seed_sample_file(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), seeded);
        let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let totals: (u32, f64) = db
            .query_row("SELECT COUNT(*), SUM(amount) FROM demo_sales", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(totals, (8, 7300.0));
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
}
