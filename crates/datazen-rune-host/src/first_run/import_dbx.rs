//! A deliberately narrow first-run import: one credential-free SQLite row
//! from DBX's existing plaintext JSON envelope. No generic LiveAdapter import.
use std::{fs::{self, File}, io::{self, Read}, os::unix::fs::MetadataExt, path::{Path, PathBuf}};
use rustix::fs::{open, Mode, OFlags};
use sha2::{Digest, Sha256};

use super::{ManualSqlite, SampleCompletion};

const LIMIT: u64 = 64 * 1024;
fn rejected() -> io::Error { io::Error::other("Unsupported or changed DBX connection export") }

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope { format: String, connections: Vec<Row> }
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    #[serde(rename="id")]
    _id: Option<String>,
    name: String,
    db_type: String,
    database: String,
}

fn read_export(path: &Path) -> io::Result<(Vec<u8>, String)> {
    if !path.is_absolute() || path.extension().and_then(|ext| ext.to_str()) != Some("json")
        || fs::canonicalize(path)? != path { return Err(rejected()); }
    let listed = fs::symlink_metadata(path)?;
    if !listed.is_file() || listed.len() > LIMIT { return Err(rejected()); }
    let fd = open(path, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?;
    let mut file = File::from(fd);
    let before = file.metadata()?;
    if !before.is_file() || before.len() > LIMIT { return Err(rejected()); }
    let mut bytes = Vec::new();
    (&mut file).take(LIMIT + 1).read_to_end(&mut bytes)?;
    let identity = |m: &fs::Metadata| (m.dev(),m.ino(),m.len(),m.mtime(),m.mtime_nsec(),m.ctime(),m.ctime_nsec());
    let opened = identity(&before);
    if identity(&listed) != opened { return Err(rejected()); }
    if bytes.len() as u64 != before.len() || bytes.len() as u64 > LIMIT
        || fs::canonicalize(path)? != path || identity(&fs::symlink_metadata(path)?) != opened
        || identity(&file.metadata()?) != opened { return Err(rejected()); }
    let revision = format!("{opened:?}:{:x}", Sha256::digest(&bytes));
    Ok((bytes, revision))
}

pub struct ImportPreview {
    export: PathBuf,
    revision: String,
    pub name: String,
    pub database: String,
}

impl ImportPreview {
    pub fn inspect(path: &Path) -> io::Result<Self> {
        let (bytes, revision) = read_export(path)?;
        // Shape gate is an allowlist, not a replacement for the DBX parser.
        // It prevents generic format detection from reopening alternate artifacts.
        let envelope: Envelope = serde_json::from_slice(&bytes).map_err(|_| rejected())?;
        let [allowed] = envelope.connections.as_slice() else { return Err(rejected()); };
        if envelope.format != "dbx-config" || allowed.db_type != "sqlite"
            || !Path::new(&allowed.database).is_absolute() || allowed.database.len() > 4096
            || allowed.database.chars().any(char::is_control) || allowed.name.trim().is_empty()
            || allowed.name.len() > 128 || allowed.name.chars().any(char::is_control) { return Err(rejected()); }
        let text = std::str::from_utf8(&bytes).map_err(|_| rejected())?;
        // Shared sniffing checks these prefixes before it reaches JSON.
        // Use an inert JSON hint, never an actual path that another format can open.
        if text.contains('<') || text.contains("ConnType=") || text.contains("jdbc-url") {
            return Err(rejected());
        }
        let parsed = datazen::connection_import::parse_import_file(Path::new("dbx-config.json"), &bytes, None).map_err(|_| rejected())?;
        let [actual] = parsed.connections.as_slice() else { return Err(rejected()); };
        if parsed.format != datazen::connection_import::ImportFormat::DbxPlain
            || !parsed.skipped.is_empty() || !parsed.groups.is_empty()
            || actual.database_type != "sqlite" || actual.name != allowed.name
            || actual.database.as_deref() != Some(allowed.database.as_str())
            || actual.username.is_some() || actual.password.is_some() || actual.host.is_some()
            || actual.port.is_some() || actual.ssh_tunnel.is_some() || actual.options.is_some() {
            return Err(rejected());
        }
        Ok(Self { export: path.into(), revision, name: actual.name.clone(), database: allowed.database.clone() })
    }

    fn verify_export(&self) -> io::Result<()> {
        if read_export(&self.export)?.1 == self.revision { Ok(()) } else { Err(rejected()) }
    }

    /// Separate explicit Test of the exact previewed database path.
    pub fn test(&self) -> io::Result<ManualSqlite> {
        self.verify_export()?;
        ManualSqlite::probe(&self.name, &self.database)
    }

    pub fn publish(&self, draft: &ManualSqlite, parent: &File, root: &Path, version: i32) -> io::Result<SampleCompletion> {
        if draft.name != self.name.trim() || draft.path != Path::new(&self.database) { return Err(rejected()); }
        super::publish_connection_with(parent, root, version, Some(draft), || self.verify_export())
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
        let preview = ImportPreview::inspect(&export).unwrap();
        assert_eq!(preview.name, "Local DB");
        assert!(!absent.exists());
        assert!(preview.test().is_err());
        payload["connections"][0]["password"] = serde_json::json!("ignored? no");
        fs::write(&export, serde_json::to_vec(&payload).unwrap()).unwrap();
        assert!(ImportPreview::inspect(&export).is_err());
        assert!(preview.verify_export().is_err());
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
            db.execute_batch("CREATE TABLE fixture(x INT); INSERT INTO fixture VALUES (1);").unwrap();
        }
        let source_bytes = fs::read(&source).unwrap();
        let bytes = serde_json::to_vec(&serde_json::json!({
            "format":"dbx-config",
            "connections":[{"id":"export-id","db_type":"sqlite","name":"Local DB","database":source}]
        })).unwrap();
        fs::write(&export, &bytes).unwrap();
        let preview = ImportPreview::inspect(&export).unwrap();
        let proof = preview.test().unwrap();
        assert!(!profile.exists());
        let saved = preview.publish(&proof, &parent, &profile, 1).unwrap();
        let store = crate::FileConnectionRepository::open(&profile.join("connections.json")).unwrap();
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

}
