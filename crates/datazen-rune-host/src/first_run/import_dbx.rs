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
mod tests {
    use super::*;
    #[test]
    fn dbx_preview_never_opens_target_and_rejects_extra_fields_or_changed_revision() {
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let export = fixture.join("export.json");
        let absent = fixture.join("missing.sqlite");
        let mut payload = serde_json::json!({"format":"dbx-config","connections":[{"id":"fixture-id","db_type":"sqlite","name":"Local DB","database":absent}]});
        fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
        let preview = ImportPreview::inspect(&export, "").unwrap();
        assert_eq!(preview.name, "Local DB");
        assert_eq!(preview.format(), "DBX");
        assert!(!absent.exists());
        assert!(preview.test().is_err());
        payload["connections"][0]["password"] = serde_json::json!("ignored? no");
        fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&export, "").is_err());
        assert!(preview.verify_export().is_err());
    }

    #[test]
    fn rejects_unknown_extensions_credentials_and_multi_row_exports() {
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let source = fixture.join("existing.sqlite");
        {
            let db = rusqlite::Connection::open(&source).unwrap();
            db.execute_batch("CREATE TABLE fixture(x INT);").unwrap();
        }
        let two_rows = serde_json::json!({
            "format":"dbx-config","connections":[
                {"id":"a","db_type":"sqlite","name":"One","database":source},
                {"id":"b","db_type":"sqlite","name":"Two","database":source}]
        });
        let credentialed = serde_json::json!({
            "format":"dbx-config","connections":[
                {"id":"a","db_type":"sqlite","name":"One","database":source,"username":"u","password":"p"}]
        });
        let plain = fixture.join("two.json");
        fs::write(&plain, serde_json::to_vec(&two_rows).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&plain, "").is_err());
        fs::write(&plain, serde_json::to_vec(&credentialed).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&plain, "").is_err());
        // A wrong extension is rejected outright, before any parsing.
        let wrong = fixture.join("export.xml");
        fs::write(&wrong, serde_json::to_vec(&two_rows).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&wrong, "").is_err());
    }

    #[test]
    fn reviewed_dbx_import_publishes_once_and_refuses_stale_export() {
        use datazen::connection::domain::ConnectionRepository;
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let export = fixture.join("export.json");
        let source = fixture.join("existing.sqlite");
        let profile = fixture.join("published");
        let rejected = fixture.join("rejected");
        let parent = File::open(&fixture).unwrap();
        {
            let db = rusqlite::Connection::open(&source).unwrap();
            db.execute_batch("CREATE TABLE fixture(x INT); INSERT INTO fixture VALUES (1);")
                .unwrap();
        }
        let source_bytes = fs::read(&source).unwrap();
        let bytes = serde_json::to_vec(&serde_json::json!({
            "format":"dbx-config",
            "connections":[{"id":"export-id","db_type":"sqlite","name":"Local DB","database":source}]
        })).unwrap();
        fs::write(&export, &bytes).unwrap();
        let (preview, proof) = ImportPreview::verify(&export, "").unwrap();
        assert_eq!(proof.name, "Local DB");
        assert!(!profile.exists());
        let saved = preview.publish(&proof, &parent, &profile, 1).unwrap();
        let store =
            crate::FileConnectionRepository::open(&profile.join("connections.json")).unwrap();
        let rows = futures_executor::block_on(store.list(&crate::host_connection_scope())).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, saved.connection_id);
        assert_eq!(rows[0].database.as_deref(), source.to_str());
        assert!(rows[0].read_only && rows[0].password.is_none());
        assert!(!profile.join("sample").exists());
        fs::write(&export, [bytes, vec![b'\n']].concat()).unwrap();
        assert!(preview.publish(&proof, &parent, &rejected, 1).is_err());
        assert!(!rejected.exists());
        assert_eq!(fs::read(&source).unwrap(), source_bytes);
    }

    #[test]
    fn a_datazen_export_with_credentials_stays_outside_the_first_run_scope() {
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let source = fixture.join("existing.sqlite");
        {
            let db = rusqlite::Connection::open(&source).unwrap();
            db.execute_batch("CREATE TABLE fixture(x INT);").unwrap();
        }
        // Plaintext DataZen JSON whose single row carries a username — the
        // parser accepts it, the first-run row gate does not.
        let payload = serde_json::json!({
            "app":"DataZen",
            "connections":[{"id":"a","name":"One","database_type":"sqlite",
                "database":source,"username":"u"}]
        });
        let export = fixture.join("export.datazenconnections");
        fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&export, "").is_err());
    }
}
