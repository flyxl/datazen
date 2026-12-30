//! The explicit sample completion operation for an admitted missing desktop profile.
use datazen_driver_bundle::file as local_db;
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
#[path = "first_run/seed_seal.rs"]
mod seed_seal;
pub use import_dbx::ImportPreview;

/// The first-run journey's AI save (React's onboarding wizard configures
/// its model-profile hook with `onSave` marking the saved profile the
/// default): persist through the same encrypted store Settings → AI edits,
/// so the profile is there the moment the main window opens. The store is
/// per-call — the live adapter is only constructed after the durable
/// commit, and the two writes (connections vs `ai/profiles.enc`) never
/// share a lock. The store assigns the identity (`existing_id: None`).
fn save_first_run_ai_profile(
    store: crate::ai_profiles::NativeAiProfileStore,
    profile: datazen_ui_api::AiModelProfile,
) -> Result<(), ()> {
    let mut profile = profile;
    profile.is_default = Some(true);
    store
        .edit(
            datazen_ui_api::native_ai_profiles::NativeAiProfileEdit::Save {
                profile,
                existing_id: None,
            },
        )
        .map(|_| ())
        .map_err(|_| ())
}

/// Stage an optional AI profile with a single final profile publication.
fn stage_ai(
    stage: &fs::StagedDirectory,
    profile: datazen_ui_api::AiModelProfile,
) -> io::Result<()> {
    stage_ai_with_store(
        stage,
        profile,
        crate::ai_profiles::NativeAiProfileStore::new,
    )
}

fn stage_ai_with_store(
    stage: &fs::StagedDirectory,
    profile: datazen_ui_api::AiModelProfile,
    make_store: impl FnOnce(&Path) -> crate::ai_profiles::NativeAiProfileStore,
) -> io::Result<()> {
    stage.verify()?;
    let ai = fs::create_directory(&stage.directory, std::ffi::OsStr::new("ai"))?;
    let path = stage.path.join("ai");
    fs::verify_directory(&ai, &path)?;
    save_first_run_ai_profile(make_store(&stage.path), profile)
        .map_err(|_| io::Error::other("Could not save the staged AI profile"))?;
    fs::verify_directory(&ai, &path)?;
    for entry in std::fs::read_dir(&path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file()
            || !matches!(
                entry.file_name().to_str(),
                Some("profiles.enc" | "profiles.lock" | ".key")
            )
        {
            return Err(fs::changed());
        }
    }
    ai.sync_all()
}

pub fn finish_with_ai(
    parent: &File,
    root: &Path,
    version: i32,
    profile: datazen_ui_api::AiModelProfile,
) -> io::Result<()> {
    sample_publish::publish_with(
        parent,
        root,
        version,
        false,
        |_, _| Ok(false),
        |stage| stage_ai(stage, profile),
        || Ok(()),
    )
    .map(|_| ())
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
pub struct ManualDatabaseFile {
    name: String,
    path: std::path::PathBuf,
    identity: String,
}

fn probe_file(path: &Path) -> io::Result<datazen_driver_bundle::file::ReadOnlyProbe> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                datazen_driver_bundle::file::probe_existing_read_only(path),
            )
            .await
            .map_err(|_| io::Error::other(format!("{} verification timed out", local_db::NAME)))?
            .map_err(|_| {
                io::Error::other(format!(
                    "Could not verify the read-only {} file",
                    local_db::NAME
                ))
            })
        })
}

impl ManualDatabaseFile {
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
    pub fn publish_with_ai(
        &self,
        parent: &File,
        root: &Path,
        version: i32,
        ai: Option<datazen_ui_api::AiModelProfile>,
    ) -> io::Result<SampleCompletion> {
        publish_connection_and_ai(parent, root, version, Some(self), ai, || Ok(()))
    }
}

/// A real seeded database file and a real connection record. Kept private until Open;
/// Back/cancel drop the unpublished generation without adopting another profile.
pub struct PreparedSample {
    stage: fs::StagedDirectory,
    seal: seed_seal::SeedSeal,
    id: String,
    root: std::path::PathBuf,
}

impl PreparedSample {
    pub fn prepare(parent: &File, root: &Path) -> io::Result<Self> {
        let base = root.parent().ok_or_else(fs::changed)?;
        fs::verify_directory(parent, base)?;
        if !fs::missing(parent, root.file_name().ok_or_else(fs::changed)?)? {
            return Err(fs::changed());
        }
        let stage = fs::StagedDirectory::new(parent, base)?;
        let sample = sample_publish::sample::stage(&stage)?;
        stage.verify()?;
        let id = uuid::Uuid::new_v4().to_string();
        let connections = stage.path.join("connections.json");
        save_connection(
            &connections,
            &sample_publish::sample::database_path(root),
            None,
            &id,
        )?;
        stage.verify()?;
        File::open(connections)?.sync_all()?;
        let seal = seed_seal::SeedSeal::capture(&stage.directory, &stage.path, sample)?;
        Ok(Self {
            stage,
            seal,
            id,
            root: root.to_owned(),
        })
    }

    /// The saved connection's stable path. The seeded file is promoted to it
    /// with the rest of the staged profile in a single non-replacing rename.
    pub fn database_path(&self) -> std::path::PathBuf {
        sample_publish::sample::database_path(&self.root)
    }

    pub fn commit_with_ai(
        &self,
        parent: &File,
        root: &Path,
        version: i32,
        ai: Option<datazen_ui_api::AiModelProfile>,
    ) -> io::Result<SampleCompletion> {
        let Some(ai) = ai else {
            return self.commit(parent, root, version);
        };
        if root != self.root {
            return Err(fs::changed());
        }
        self.seal
            .verify(&self.stage.directory, &self.stage.path, false)?;
        // Keep the ready seed untouched on failure: stage the same fixture and
        // connection ID anew so retry cannot publish partial AI artifacts.
        let result = sample_publish::publish_with(
            parent,
            root,
            version,
            true,
            |staged, database| save_connection(staged, database, None, &self.id).map(|()| true),
            |stage| stage_ai(stage, ai),
            || {
                self.seal
                    .verify(&self.stage.directory, &self.stage.path, false)
            },
        )?;
        Ok(SampleCompletion {
            connection_id: self.id.clone(),
            parent_synced: result == sample_publish::Publication::Committed,
        })
    }

    pub fn commit(&self, parent: &File, root: &Path, version: i32) -> io::Result<SampleCompletion> {
        if root != self.root {
            return Err(fs::changed());
        }
        self.seal
            .verify(&self.stage.directory, &self.stage.path, false)?;
        let result = sample_publish::finish(&self.stage, parent, root, version, || {
            self.seal
                .verify(&self.stage.directory, &self.stage.path, true)
        })?;
        Ok(SampleCompletion {
            connection_id: self.id.clone(),
            parent_synced: result == sample_publish::Publication::Committed,
        })
    }
}

fn save_connection(
    staged: &Path,
    sample_database: &Path,
    manual: Option<&ManualDatabaseFile>,
    id: &str,
) -> io::Result<()> {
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
        id: id.to_owned(),
        name: manual
            .map_or(SAMPLE_CONNECTION_NAME, |manual| manual.name.as_str())
            .into(),
        database_type: local_db::ENGINE.into(),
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
        color_tag: manual.is_none().then(|| "#4fc3f7".into()),
        group: manual.is_none().then(|| "Sample".into()),
        last_connected_at: None,
        server_version: None,
        options: None,
        read_only: manual.is_some(),
        pinned: false,
    };
    futures_executor::block_on(repository.save(&crate::host_connection_scope(), config))
        .map_err(|_| io::Error::other("Could not save the onboarding connection"))
}

fn publish_connection(
    parent: &File,
    root: &Path,
    version: i32,
    manual: Option<&ManualDatabaseFile>,
) -> io::Result<SampleCompletion> {
    publish_connection_with(parent, root, version, manual, || Ok(()))
}

fn publish_connection_with(
    parent: &File,
    root: &Path,
    version: i32,
    manual: Option<&ManualDatabaseFile>,
    verify_export: impl FnOnce() -> io::Result<()>,
) -> io::Result<SampleCompletion> {
    publish_connection_and_ai(parent, root, version, manual, None, verify_export)
}

fn publish_connection_and_ai(
    parent: &File,
    root: &Path,
    version: i32,
    manual: Option<&ManualDatabaseFile>,
    ai: Option<datazen_ui_api::AiModelProfile>,
    verify_export: impl FnOnce() -> io::Result<()>,
) -> io::Result<SampleCompletion> {
    let id = uuid::Uuid::new_v4().to_string();
    let result = sample_publish::publish_with(
        parent,
        root,
        version,
        manual.is_none(),
        |staged, sample_database| {
            save_connection(staged, sample_database, manual, &id).map(|()| true)
        },
        |stage| match ai {
            Some(profile) => stage_ai(stage, profile),
            None => Ok(()),
        },
        || {
            if let Some(manual) = manual {
                let current = probe_file(&manual.path)?;
                if current.canonical_path != manual.path || current.file_identity != manual.identity
                {
                    return Err(io::Error::other(format!(
                        "The {} source changed after testing",
                        local_db::NAME
                    )));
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
    fn ai_profile_is_encrypted_and_readable_only_after_generation_publish() {
        let fixture = tempfile::tempdir().unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let parent = File::open(&base).unwrap();
        let root = base.join("profile");
        let profile = serde_json::from_value::<datazen_ui_api::AiModelProfile>(serde_json::json!({
            "id": "", "name": "Synthetic onboarding", "model": "fixture", "providerType": "open_ai",
            "apiKey": "fixture-only-value", "safetyGate": {
                "redactCredentials": true, "dataEgressLevel": "strict", "maxSampleRows": 0,
                "dbToolPolicy": "disabled", "mcpToolPolicy": "disabled", "requireSqlConfirm": true,
                "maxContextBytes": 1024, "maxToolRounds": 1, "maxToolTokens": 1024,
                "maxToolResultBytes": 1024, "maxToolDurationSecs": 30, "apiRetries": 0
            }
        }))
        .unwrap();
        let publish = |profile, fail| {
            sample_publish::publish_with(
                &parent,
                &root,
                1,
                false,
                |_, _| Ok(false),
                |stage| {
                    stage_ai_with_store(
                        stage,
                        profile,
                        crate::ai_profiles::NativeAiProfileStore::with_file_key,
                    )
                },
                || {
                    assert!(!root.exists());
                    if fail {
                        Err(io::Error::other("fixture refuses final promotion"))
                    } else {
                        Ok(())
                    }
                },
            )
        };
        assert!(publish(profile.clone(), true).is_err());
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        publish(profile, false).unwrap();
        let store = crate::ai_profiles::NativeAiProfileStore::with_file_key(&root);
        let active = store.profiles().unwrap();
        assert_eq!(active.profiles[0].name, "Synthetic onboarding");
        assert_eq!(active.active_profile_id, active.profiles[0].id);
        assert!(active.profiles[0].api_key.is_none());
        let ciphertext = fs::read_to_string(root.join("ai/profiles.enc")).unwrap();
        assert!(!ciphertext.contains("fixture-only-value"));
        assert!(root.join("settings.json").is_file());
    }

    #[test]
    fn selecting_sample_seeds_once_before_open_and_cancelling_does_not_complete() {
        use std::os::unix::fs::MetadataExt;
        let fixture = tempfile::tempdir().unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let parent = File::open(&base).unwrap();
        let root = base.join("profile");
        {
            let preview = PreparedSample::prepare(&parent, &root).unwrap();
            assert!(!preview.stage.path.join("settings.json").exists());
            assert!(preview.stage.path.join("connections.json").is_file());
        }
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        let preview = PreparedSample::prepare(&parent, &root).unwrap();
        let staged = preview.stage.path.join("sample/playground.db");
        let inode = fs::metadata(&staged).unwrap().ino();
        let db = rusqlite::Connection::open_with_flags(
            &staged,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM demo_sales", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            8
        );
        drop(db);
        assert!(!root.exists());
        let path = preview.database_path();
        preview.commit(&parent, &root, 1).unwrap();
        assert_eq!(fs::metadata(path).unwrap().ino(), inode);
        assert!(root.join("settings.json").is_file());
    }

    #[test]
    fn prepared_sample_refuses_sidecars_replacement_and_mutation_during_review() {
        let fixture = tempfile::tempdir().unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let parent = File::open(&base).unwrap();
        let root = base.join("profile");
        for attack in 0..3 {
            let sample = PreparedSample::prepare(&parent, &root).unwrap();
            let db = sample.stage.path.join("sample/playground.db");
            match attack {
                0 => fs::write(db.with_file_name("playground.db-wal"), b"unexpected").unwrap(),
                1 => {
                    let bytes = fs::read(&db).unwrap();
                    fs::remove_file(&db).unwrap();
                    fs::write(&db, bytes).unwrap();
                }
                _ => fs::write(sample.stage.path.join("connections.json"), b"{}").unwrap(),
            }
            assert!(sample.commit(&parent, &root, 1).is_err());
            assert!(!root.exists());
        }
    }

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
        assert!(ManualDatabaseFile::probe("bad", "relative.sqlite").is_err());
        let draft = ManualDatabaseFile::probe("Read-only data", source.to_str().unwrap()).unwrap();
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

/// Explicitly requested onboarding and Settings calls use the same fixed
/// loopback-only catalog transport. No saved credential is consulted.
pub fn begin_local_model_action(
    request: datazen_ui_api::native_ai_profiles::LocalModelAction,
) -> Option<datazen_ui_api::native_ai_profiles::LocalModelDelivery> {
    crate::ai_profiles::begin_local_model_action(request)
}

/// Credentials are consumed only by the pinned official catalog transport.
/// No endpoint or provider string is accepted from the wizard.
pub fn begin_openai_catalog(
    api_key: String,
    validate: bool,
) -> Option<datazen_ui_api::native_ai_profiles::LocalModelDelivery> {
    crate::ai_profiles::official_catalog::begin_official_catalog(api_key, validate)
}
