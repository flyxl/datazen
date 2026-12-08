//! The explicit sample completion operation for an admitted missing desktop profile.
use std::{fs::File, io, path::Path};

use datazen::connection::domain::ConnectionRepository;
use datazen_driver_api::{ConnectionConfig, SslMode};

#[path = "first_run.rs"]
mod admission;
pub use admission::Fresh;

#[path = "first_run/fs.rs"]
mod fs;
#[path = "first_run/import_dbx.rs"]
mod import_dbx;
#[path = "first_run/sample_publish.rs"]
mod sample_publish;
pub use import_dbx::ImportPreview;

/// The first-run journey's AI save (React's onboarding wizard configures
/// its model-profile hook with `onSave` marking the saved profile the
/// default): persist through the same encrypted store Settings → AI edits,
/// so the profile is there the moment the main window opens. The store is
/// per-call — the live adapter is only constructed after the durable
/// commit, and the two writes (connections vs `ai/profiles.enc`) never
/// share a lock. The store assigns the identity (`existing_id: None`).
pub fn save_first_run_ai_profile(
    data_dir: &Path,
    profile: datazen_ui_api::AiModelProfile,
) -> Result<(), ()> {
    let mut profile = profile;
    profile.is_default = Some(true);
    crate::ai_profiles::NativeAiProfileStore::new(data_dir)
        .edit(
            datazen_ui_api::native_ai_profiles::NativeAiProfileEdit::Save {
                profile,
                existing_id: None,
            },
        )
        .map(|_| ())
        .map_err(|_| ())
}

/// The first-run import pre-check (React's `detect_connection_import_path`
/// invoke): does this client have a supported config on this machine? An
/// unknown source id answers false (failures degrade to "nothing
/// detected", exactly like a rejected promise in the hook).
pub fn detect_import_source(source: &str) -> bool {
    detect_import_source_path(source).is_some()
}

/// The pre-check's full answer (the T346 `DetectPath` effect): the detected
/// config's display path when found, `None` otherwise. The import step's
/// data-path field consumes it; the welcome card only reads found/not-found.
pub fn detect_import_source_path(source: &str) -> Option<String> {
    use datazen::connection_import::{detect_import_path, ImportApp, PathContext};
    let app = ImportApp::parse(source).ok()?;
    let detected = detect_import_path(app, &PathContext::from_env());
    detected.found.then(|| detected.path)
}

pub const SAMPLE_CONNECTION_NAME: &str = "Sample Playground";

#[derive(Debug)]
pub struct SampleCompletion {
    pub connection_id: String,
    /// False means the profile was published, but syncing its parent failed.
    /// The caller must not retry publication or delete the committed profile.
    pub parent_synced: bool,
}

/// Called only after explicit Open, using the canonical parent descriptor
/// retained by first-run admission. No profile directory is taken over.
pub fn publish(parent: &File, root: &Path, version: i32) -> io::Result<SampleCompletion> {
    publish_connection(parent, root, version, None)
}

/// A successful local probe binds the exact draft path/file identity.
pub struct ManualSqlite {
    name: String,
    path: std::path::PathBuf,
    identity: String,
}

fn probe_file(path: &Path) -> io::Result<datazen_driver_sqlite::ExistingSqliteReadOnlyProbe> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                datazen_driver_sqlite::probe_existing_read_only(path),
            )
            .await
            .map_err(|_| io::Error::other("SQLite verification timed out"))?
            .map_err(|_| io::Error::other("Could not verify the read-only SQLite file"))
        })
}

impl ManualSqlite {
    pub fn probe(name: &str, path: &str) -> io::Result<Self> {
        let name = name.trim();
        if name.is_empty()
            || name.len() > 128
            || name.chars().any(char::is_control)
            || path.len() > 4096
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid connection name or database path",
            ));
        }
        let witness = probe_file(Path::new(path))?;
        Ok(Self {
            name: name.to_owned(),
            path: witness.canonical_path,
            identity: witness.file_identity,
        })
    }

    pub fn publish(
        &self,
        parent: &File,
        root: &Path,
        version: i32,
    ) -> io::Result<SampleCompletion> {
        publish_connection(parent, root, version, Some(self))
    }
}

fn publish_connection(
    parent: &File,
    root: &Path,
    version: i32,
    manual: Option<&ManualSqlite>,
) -> io::Result<SampleCompletion> {
    publish_connection_with(parent, root, version, manual, || Ok(()))
}

fn publish_connection_with(
    parent: &File,
    root: &Path,
    version: i32,
    manual: Option<&ManualSqlite>,
    verify_export: impl FnOnce() -> io::Result<()>,
) -> io::Result<SampleCompletion> {
    let id = uuid::Uuid::new_v4().to_string();
    let result = sample_publish::publish(
        parent,
        root,
        version,
        manual.is_none(),
        |staged, sample_database| {
            let database = manual.map_or(sample_database, |manual| manual.path.as_path());

            let database = database.to_str().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Sample location is not valid UTF-8",
                )
            })?;
            let repository = crate::FileConnectionRepository::open(staged)
                .map_err(|_| io::Error::other("Could not open the staged connection store"))?;
            let config = ConnectionConfig {
                id: id.clone(),
                name: manual
                    .map_or(SAMPLE_CONNECTION_NAME, |manual| manual.name.as_str())
                    .into(),
                database_type: "sqlite".into(),
                database: Some(database.into()),
                host: None,
                port: None,
                schema: None,
                username: None,
                password: None,
                ssl_mode: SslMode::default(),
                connection_timeout: 30,
                max_pool_size: 10,
                ssh_tunnel: None,
                tunnel_kind: None,
                tunnel_id: None,
                http_proxy_tunnel: None,
                websocket_tunnel: None,
                color_tag: None,
                group: None,
                last_connected_at: None,
                server_version: None,
                options: None,
                read_only: manual.is_some(),
                pinned: false,
            };
            futures_executor::block_on(repository.save(&crate::host_connection_scope(), config))
                .map_err(|_| io::Error::other("Could not save the onboarding connection"))
        },
        || {
            if let Some(manual) = manual {
                let current = probe_file(&manual.path)?;
                if current.canonical_path != manual.path || current.file_identity != manual.identity
                {
                    return Err(io::Error::other("The SQLite source changed after testing"));
                }
            }
            verify_export()
        },
    )?;
    Ok(SampleCompletion {
        connection_id: id,
        parent_synced: result == sample_publish::Publication::Committed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn stages_manual_then_publishes_read_only_and_refuses_replaced_source() {
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let parent = File::open(&fixture).unwrap();
        let make = |path: &Path| {
            let db = rusqlite::Connection::open(path).unwrap();
            db.execute_batch(
                "CREATE TABLE check_only(value INTEGER); INSERT INTO check_only VALUES(1);",
            )
            .unwrap();
        };
        let source = fixture.join("source.sqlite");
        let replaced = fixture.join("replaced.sqlite");
        let profile = fixture.join("manual-profile");
        let rejected = fixture.join("rejected-profile");
        make(&source);
        assert!(ManualSqlite::probe("bad", "relative.sqlite").is_err());
        let draft = ManualSqlite::probe("Read-only data", source.to_str().unwrap()).unwrap();
        assert!(!profile.exists());
        let bytes = fs::read(&source).unwrap();
        let completed = draft.publish(&parent, &profile, 1).unwrap();
        let repo =
            crate::FileConnectionRepository::open(&profile.join("connections.json")).unwrap();
        let rows = futures_executor::block_on(repo.list(&crate::host_connection_scope())).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, completed.connection_id);
        assert_eq!(rows[0].database.as_deref(), source.to_str());
        assert!(rows[0].read_only);
        assert!(!profile.join("sample").exists());
        assert_eq!(fs::read(&source).unwrap(), bytes);
        fs::rename(&source, &replaced).unwrap();
        make(&source);
        assert!(draft.publish(&parent, &rejected, 1).is_err());
        assert!(!rejected.exists());
        assert_eq!(fs::read(&replaced).unwrap(), bytes);
    }

    #[test]
    fn publishes_and_reopens_the_real_native_connection_repository() {
        let temp = tempfile::tempdir().unwrap();
        let fixture = temp.path().canonicalize().unwrap();
        let parent = File::open(&fixture).unwrap();
        let root = fixture.join("profile");
        let result = publish(&parent, &root, 1).unwrap();
        assert!(result.parent_synced);
        let path = root.join("connections.json");
        let original = fs::read(&path).unwrap();
        let store = crate::FileConnectionRepository::open(&path).unwrap();
        let rows = futures_executor::block_on(store.list(&crate::host_connection_scope())).unwrap();
        assert_eq!(rows.len(), 1);
        let sample = &rows[0];
        let db_path = root.join("sample/playground.db");
        assert_eq!(sample.id, result.connection_id);
        assert_eq!(sample.name, SAMPLE_CONNECTION_NAME);
        assert_eq!(sample.database_type.as_str(), "sqlite");
        assert_eq!(sample.database.as_deref(), db_path.to_str());
        assert!(sample.host.is_none() && sample.username.is_none() && sample.password.is_none());
        let db = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM demo_sales", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            8
        );
        let mut entries: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            [
                "connections.json",
                "connections.json.lock",
                "sample",
                "settings.json"
            ]
        );
        assert!(publish(&parent, &root, 1).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }
}
