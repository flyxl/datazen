//! A deliberately narrow first-run import: one credential-free local database row from
//! a connection export the kernel parser accepts (DataZen, TablePlus, DBX).
//! No generic LiveAdapter import, and no client-config takeover: the file flow
//! only, exactly like the verified first-run claims.
use datazen_driver_bundle::file as local_db;
use rustix::fs::{open, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::{ManualDatabaseFile, SampleCompletion};

const LIMIT: u64 = 64 * 1024;
fn rejected() -> io::Error {
    io::Error::other("Unsupported or changed connection export")
}

/// The export extensions the first-run file flow accepts — React's
/// `ConnectionImportFields` formats hint (DataZen / TablePlus / DBX), plus the
/// plaintext DBX JSON export the verified claims cover.
const EXPORT_EXTENSIONS: [&str; 4] = [
    "json",
    "datazenconnection",
    "datazenconnections",
    "tableplusconnection",
];

fn read_export(path: &Path) -> io::Result<(Vec<u8>, String)> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !path.is_absolute()
        || !EXPORT_EXTENSIONS.contains(&extension.as_str())
        || fs::canonicalize(path)? != path
    {
        return Err(rejected());
    }
    let listed = fs::symlink_metadata(path)?;
    if !listed.is_file() || listed.len() > LIMIT {
        return Err(rejected());
    }
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let mut file = File::from(fd);
    let before = file.metadata()?;
    if !before.is_file() || before.len() > LIMIT {
        return Err(rejected());
    }
    let mut bytes = Vec::new();
    (&mut file).take(LIMIT + 1).read_to_end(&mut bytes)?;
    let identity = |m: &fs::Metadata| {
        (
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    };
    let opened = identity(&before);
    if identity(&listed) != opened {
        return Err(rejected());
    }
    if bytes.len() as u64 != before.len()
        || bytes.len() as u64 > LIMIT
        || fs::canonicalize(path)? != path
        || identity(&fs::symlink_metadata(path)?) != opened
        || identity(&file.metadata()?) != opened
    {
        return Err(rejected());
    }
    let revision = format!("{opened:?}:{:x}", Sha256::digest(&bytes));
    Ok((bytes, revision))
}

pub struct ImportPreview {
    export: PathBuf,
    revision: String,
    format: datazen::connection_import::ImportFormat,
    pub name: String,
    pub database: String,
}

impl ImportPreview {
    /// Parse the export through the kernel's import parser (the same one
    /// React's file flow uses), then gate the result to the first-run scope:
    /// exactly one bundled file connection, an absolute local database path, and
    /// no credentials, host, port, tunnel or driver options anywhere. The
    /// kernel parse replaces the old DBX-only envelope shape gate; the row
    /// gate plus the file-identity revision below remain the security
    /// boundary.
    pub fn inspect(path: &Path, password: &str) -> io::Result<Self> {
        let (bytes, revision) = read_export(path)?;
        let password = (!password.is_empty()).then_some(password);
        let parsed = datazen::connection_import::parse_import_file(path, &bytes, password)
            .map_err(|_| rejected())?;
        use datazen::connection_import::ImportFormat::{
            DataZen, DbxEncrypted, DbxPlain, TablePlus,
        };
        if !matches!(parsed.format, DataZen | TablePlus | DbxPlain | DbxEncrypted) {
            return Err(rejected());
        }
        let [allowed] = parsed.connections.as_slice() else {
            return Err(rejected());
        };
        if !parsed.skipped.is_empty()
            || !parsed.groups.is_empty()
            || !local_db::supports(&allowed.database_type)
            || allowed
                .database
                .as_deref()
                .is_none_or(|database| !Path::new(database).is_absolute())
            || allowed.database.as_deref().is_some_and(|database| {
                database.len() > 4096 || database.chars().any(char::is_control)
            })
            || allowed.name.trim().is_empty()
            || allowed.name.len() > 128
            || allowed.name.chars().any(char::is_control)
            || allowed.username.is_some()
            || allowed.password.is_some()
            || allowed.host.is_some()
            || allowed.port.is_some()
            || allowed.ssh_tunnel.is_some()
            || allowed.options.is_some()
        {
            return Err(rejected());
        }
        let database = allowed.database.clone().unwrap_or_default();
        let name = allowed.name.trim().to_owned();
        Ok(Self {
            export: path.into(),
            revision,
            format: parsed.format,
            name,
            database,
        })
    }

    /// The summary's source label (React's `result.sourceFormat`).
    pub fn format(&self) -> &'static str {
        datazen::connection_import::format_label(self.format)
    }

    fn verify_export(&self) -> io::Result<()> {
        if read_export(&self.export)?.1 == self.revision {
            Ok(())
        } else {
            Err(rejected())
        }
    }

    /// Separate explicit Test of the exact previewed database path.
    pub fn test(&self) -> io::Result<ManualDatabaseFile> {
        self.verify_export()?;
        ManualDatabaseFile::probe(&self.name, &self.database)
    }

    /// The import submit's one-shot verification (the T346 `ImportAtPath`
    /// effect): parse-gate the export, then read-only test its database. The
    /// returned pair is the commit's proof.
    pub fn verify(path: &Path, password: &str) -> io::Result<(ImportPreview, ManualDatabaseFile)> {
        let preview = Self::inspect(path, password)?;
        let verified = preview.test()?;
        Ok((preview, verified))
    }

    pub fn publish(
        &self,
        draft: &ManualDatabaseFile,
        parent: &File,
        root: &Path,
        version: i32,
    ) -> io::Result<SampleCompletion> {
        self.publish_with_ai(draft, parent, root, version, None)
    }

    pub fn publish_with_ai(
        &self,
        draft: &ManualDatabaseFile,
        parent: &File,
        root: &Path,
        version: i32,
        ai: Option<datazen_ui_api::AiModelProfile>,
    ) -> io::Result<SampleCompletion> {
        if draft.name != self.name.trim() || draft.path != Path::new(&self.database) {
            return Err(rejected());
        }
        super::publish_connection_and_ai(parent, root, version, Some(draft), ai, || {
            self.verify_export()
        })
    }
}

#[cfg(test)]
#[path = "import_dbx/tests.rs"]
mod tests;
