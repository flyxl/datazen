//! File identity checks shared by backup selection, execution and publication.
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use std::{io, path::Path};

pub const UNSUPPORTED: &str = "The selected connection does not support native SQLite backup.";
pub const NO_IDENTITY: &str = "The SQLite file identity is unavailable.";
pub const SOURCE_CHANGED: &str = "The SQLite backup source file changed. Pick the output again.";

pub async fn source_identity(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    database: &str,
) -> Result<String, &'static str> {
    driver
        .physical_database_identity(handle, database)
        .await
        .ok()
        .flatten()
        .ok_or("Could not verify the SQLite backup source file.")
}

/// A different name may still be a hard link to the open database.
pub fn verify_destination(path: &Path, source: Option<&str>) -> io::Result<()> {
    let Some(source) = source else {
        return Ok(());
    };
    // Never open a replacement pipe or device to compare identities.
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::Error::other("Choose a writable file for this job."));
    }
    let destination = super::identity(path).map_err(|_| {
        io::Error::other("Could not verify the existing SQLite backup output file.")
    })?;
    if destination == source {
        return Err(io::Error::other(
            "Choose a backup file different from the SQLite source database.",
        ));
    }
    Ok(())
}
