//! Local encrypted persistence for connections, settings, and history.

mod ai_config;
pub(crate) mod ai_memory;
pub(crate) mod ai_sessions;
mod ai_write_audit;
pub(crate) mod app_db;
mod connections;
pub(crate) mod favorites;
mod history;
pub(crate) mod history_db;
pub(crate) mod key_backend;
mod key_codec;
mod key_store;
mod mcp_audit;
mod migration_profile_reader;
mod models;
mod named_views;
pub(crate) mod platform_profiles;
mod platform_vault;
mod schema_diff_profiles;
mod settings;
mod sync_profiles;
mod sync_tasks;
mod transfer_profiles;
mod tunnels;

/// Where the AES master key lives. Resolved **once** at startup
/// (`key_backend::resolve_key_backend`) and threaded down explicitly — the
/// backend is a startup-time fact, never a per-call env lookup.
pub(crate) use key_backend::KeyBackend;

pub use ai_write_audit::{
    new_ai_write_audit_record, AiWriteAuditLog, AiWriteAuditRecord, NewAiWriteAuditRecord,
    AI_WRITE_AUDIT_FILE,
};
#[allow(unused_imports)] // public re-exports for IPC / other modules
pub use app_db::{
    AppDb, AppDbError, DashboardRecord, WidgetRecord, WidgetRunRecord, WorkflowRecord,
    WorkflowVisibility, APP_DB_FILE,
};
pub(crate) use favorites::NewFavorite;
pub use history_db::{
    HistoryDb, HistoryOrder, HistoryScope, MigrationProfileRef, MigrationRunFilter,
    MigrationRunPage, MigrationRunRecord, QueryHistoryFilter, QueryHistoryPage,
};
pub use mcp_audit::{new_audit_record, McpAuditLog, McpAuditRecord, MCP_AUDIT_FILE};
pub use models::{FavoriteQuery, QueryHistoryEntry, SyncTask};
// The named-view DTO itself is the shared layer's
// (`datazen::named_views`); the store only contributes
// the persistence and the id minter.
pub use named_views::HostViewIdMinter;
pub use settings::{AppSettings, OnboardingState, ONBOARDING_VERSION};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::Manager;
use thiserror::Error;
use tokio::sync::{Mutex, RwLock};

use favorites::FavoritesRepository;
use models::StoreCache;
/// Bundle identifier — must match `tauri.conf.json` `"identifier"`.
pub const APP_IDENTIFIER: &str = "com.tbeasy.datazen";

/// Monotonic counter so temp file names stay unique within this process,
/// even for back-to-back writes to the same target file.
static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Encrypted JSON store rooted at the per-app data directory.
pub struct DesktopRepository {
    pub(super) data_dir: PathBuf,
    pub(super) encryption_key: [u8; 32],
    pub(super) cache: Arc<RwLock<StoreCache>>,
    /// Serializes disk writes so concurrent saves to the same file cannot
    /// clobber each other's temp files or leave stale snapshots on disk.
    pub(super) write_lock: Mutex<()>,
    history_db: Arc<HistoryDb>,
    app_db: Arc<AppDb>,
    favorites: Arc<FavoritesRepository>,
}

#[derive(Debug, Error)]
pub enum DesktopRepositoryError {
    #[error("Initialization error: {0}")]
    InitError(String),

    #[error("Read error: {0}")]
    ReadError(String),

    #[error("Write error: {0}")]
    WriteError(String),

    #[error("Parse error: {0}")]
    ParseError(String),

    #[error("Encryption error: {0}")]
    EncryptionError(String),
}
impl DesktopRepository {
    pub fn data_dir(&self) -> &PathBuf {
        &self.data_dir
    }

    pub fn history_db(&self) -> Arc<HistoryDb> {
        self.history_db.clone()
    }

    pub fn app_db(&self) -> Arc<AppDb> {
        self.app_db.clone()
    }

    /// Optional app-data directory override via env `DATAZEN_DATA_DIR`.
    /// Lets E2E/headless harnesses isolate runs from production app data;
    /// unset/empty env keeps the default platform location.
    fn data_dir_override() -> Option<std::path::PathBuf> {
        std::env::var_os("DATAZEN_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
    }

    /// Default app data directory for headless entry points (MCP stdio, early logging).
    /// Matches Tauri `app_data_dir()` for the configured bundle identifier.
    pub fn default_app_data_dir() -> Result<PathBuf, DesktopRepositoryError> {
        if let Some(dir) = Self::data_dir_override() {
            return Ok(dir);
        }
        dirs::data_dir()
            .map(|d| d.join(APP_IDENTIFIER))
            .ok_or_else(|| DesktopRepositoryError::InitError("Cannot determine data dir".into()))
    }

    pub async fn init(app_handle: &tauri::AppHandle) -> Result<Self, DesktopRepositoryError> {
        let data_dir = match Self::data_dir_override() {
            Some(dir) => dir,
            None => app_handle
                .path()
                .app_data_dir()
                .map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?,
        };
        // Backend selection is a **startup-time fact**: `DATAZEN_KEYRING` is read
        // exactly once, here, and the result is passed down explicitly. Nothing
        // on the request path re-reads the process environment, so no other
        // thread can redirect a running store to the OS keychain.
        let backend = key_backend::resolve_key_backend();
        Self::init_with_path(&data_dir, backend).await
    }

    /// Where favorites live when `AppSettings::favorites_root` is unset.
    ///
    /// This is `{appData}/favorites` — deliberately *not* inside a cloud
    /// drive. The platform app-data directory does not sync, which is exactly
    /// why `favorites_root` is configurable (plan §2.6.3).
    pub fn default_favorites_root(data_dir: &Path) -> PathBuf {
        data_dir.join("favorites")
    }

    pub async fn init_with_path(
        data_dir: &std::path::Path,
        backend: KeyBackend,
    ) -> Result<Self, DesktopRepositoryError> {
        tokio::fs::create_dir_all(data_dir)
            .await
            .map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?;

        let encryption_key = Self::get_or_create_encryption_key(data_dir, backend).await?;

        let history_db = HistoryDb::open(data_dir)
            .map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?;
        let app_db =
            AppDb::open(data_dir).map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?;

        let store = Self {
            data_dir: data_dir.to_path_buf(),
            encryption_key,
            cache: Arc::new(RwLock::new(StoreCache::default())),
            write_lock: Mutex::new(()),
            history_db,
            app_db,
            favorites: Arc::new(
                FavoritesRepository::open(&Self::default_favorites_root(data_dir))
                    .map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?,
            ),
        };

        store.load_all().await?;
        // A configured root wins over the default, so the favorites of an
        // existing install follow the folder the user chose.
        let configured = store.get_settings().await.favorites_root;
        if let Some(configured) = configured.as_deref().map(str::trim) {
            if !configured.is_empty() {
                if let Err(e) = store.favorites.set_root(Path::new(configured)) {
                    tracing::warn!(
                        root = configured,
                        error = %e,
                        "Configured favorites root is unusable; falling back to the default"
                    );
                }
            }
        }
        store.migrate_legacy_favorites().await;
        Ok(store)
    }

    /// Export any `favorite_queries` rows still in SQLite into `.sql` files.
    ///
    /// Runs after the favorites root is settled, because that root is the
    /// destination. A failure is logged and stepped over rather than returned:
    /// the legacy table is still intact, so the next launch retries — and
    /// refusing to start the app over a favorites export would trade a
    /// recoverable annoyance for an unrecoverable one.
    async fn migrate_legacy_favorites(&self) {
        let history_db = Arc::clone(&self.history_db);
        let favorites = Arc::clone(&self.favorites);
        let result = tokio::task::spawn_blocking(move || {
            favorites::migrate::migrate_legacy_favorites(&history_db, &favorites)
        })
        .await;
        match result {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => tracing::error!(
                error = %e,
                "Favorites migration failed; legacy rows stay in SQLite and will be retried next launch"
            ),
            Err(e) => tracing::error!(
                error = %e,
                "Favorites migration task could not be scheduled; will retry next launch"
            ),
        }
    }

    async fn get_or_create_encryption_key(
        data_dir: &std::path::Path,
        backend: KeyBackend,
    ) -> Result<[u8; 32], DesktopRepositoryError> {
        let data_dir = data_dir.to_path_buf();
        tokio::task::spawn_blocking(move || {
            key_store::load_or_create_master_key(&data_dir, backend)
        })
        .await
        .map_err(|e| DesktopRepositoryError::InitError(e.to_string()))?
    }

    /// Base64 encoding of the master encryption key (for user export via S1+ dialog).
    pub fn encryption_key_b64(&self) -> String {
        BASE64.encode(self.encryption_key)
    }

    #[cfg(test)]
    pub(crate) async fn get_or_create_encryption_key_for_test(
        data_dir: &std::path::Path,
        backend: KeyBackend,
    ) -> Result<[u8; 32], DesktopRepositoryError> {
        Self::get_or_create_encryption_key(data_dir, backend).await
    }

    pub(super) fn encrypt(&self, plaintext: &str) -> Result<String, DesktopRepositoryError> {
        let key = Key::<Aes256Gcm>::from_slice(&self.encryption_key);
        let cipher = Aes256Gcm::new(key);

        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| DesktopRepositoryError::EncryptionError(e.to_string()))?;

        let mut combined = nonce_bytes.to_vec();
        combined.extend(ciphertext);
        Ok(BASE64.encode(combined))
    }

    pub(super) fn decrypt(&self, encrypted: &str) -> Result<String, DesktopRepositoryError> {
        let combined = BASE64
            .decode(encrypted)
            .map_err(|e| DesktopRepositoryError::EncryptionError(e.to_string()))?;

        if combined.len() < 12 {
            return Err(DesktopRepositoryError::EncryptionError(
                "Invalid encrypted payload".into(),
            ));
        }

        let (nonce_bytes, ciphertext) = combined.split_at(12);
        let nonce = Nonce::from_slice(nonce_bytes);
        let key = Key::<Aes256Gcm>::from_slice(&self.encryption_key);
        let cipher = Aes256Gcm::new(key);

        let plaintext = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|e| DesktopRepositoryError::EncryptionError(e.to_string()))?;

        String::from_utf8(plaintext)
            .map_err(|e| DesktopRepositoryError::EncryptionError(e.to_string()))
    }

    async fn load_all(&self) -> Result<(), DesktopRepositoryError> {
        let mut cache = self.cache.write().await;

        cache.connections = self.load_connections_from_disk().await?;
        cache.platform_profiles = self.load_platform_metadata().await?;
        cache.tunnels = self.load_tunnels_from_disk().await?;

        // First launch: store is empty, nothing to seed.
        // Users create connections via the UI.

        cache.groups = self
            .load_json_file::<Vec<String>>("groups.json")
            .await
            .unwrap_or_default();

        // First run vs upgrade: only a data dir that has never persisted
        // `settings.json` is a fresh installation. An existing file (even an
        // unreadable one) means this user upgraded, so the first-run journey
        // must stay hidden — see `resolve_loaded_onboarding`.
        let settings_path = self.data_dir.join("settings.json");
        let (settings, persist_settings) = if settings_path.exists() {
            match self.load_json_file::<AppSettings>("settings.json").await {
                Ok(mut settings) => {
                    let needs_persist = settings.resolve_loaded_onboarding();
                    (settings, needs_persist)
                }
                Err(_) => {
                    let mut settings = AppSettings::default_for_first_run();
                    settings.onboarding =
                        Some(OnboardingState::for_existing_install(ONBOARDING_VERSION));
                    (settings, true)
                }
            }
        } else {
            (AppSettings::default_for_first_run(), true)
        };
        cache.settings = settings;

        if persist_settings {
            // Materialize the resolved state so the next launch reads it back
            // instead of re-deriving it (a settings write after a first launch
            // must not turn a fresh install into an "upgrade").
            let snapshot = cache.settings.clone();
            if let Err(e) = self.save_json_file("settings.json", &snapshot).await {
                tracing::warn!("failed to persist initial settings.json: {e}");
            }
        }

        // favorites / sync_tasks / ai_config stay unloaded
        // until their respective flows call ensure_* below.

        Ok(())
    }

    pub(super) async fn load_json_file<T>(
        &self,
        filename: &str,
    ) -> Result<T, DesktopRepositoryError>
    where
        T: for<'de> Deserialize<'de>,
    {
        let path = self.data_dir.join(filename);
        if !path.exists() {
            return Err(DesktopRepositoryError::ReadError("missing".into()));
        }

        let content = tokio::fs::read_to_string(&path)
            .await
            .map_err(|e| DesktopRepositoryError::ReadError(e.to_string()))?;

        serde_json::from_str(&content)
            .map_err(|e| DesktopRepositoryError::ParseError(e.to_string()))
    }

    pub(super) async fn write_file_atomic(
        path: &std::path::Path,
        content: impl AsRef<[u8]>,
    ) -> Result<(), DesktopRepositoryError> {
        let parent = path.parent().ok_or_else(|| {
            DesktopRepositoryError::WriteError("path has no parent directory".into())
        })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| DesktopRepositoryError::WriteError("invalid file name".into()))?;
        let tmp_path = Self::unique_tmp_path(parent, file_name);

        tokio::fs::write(&tmp_path, content.as_ref())
            .await
            .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
        tokio::fs::rename(&tmp_path, path)
            .await
            .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;

        Ok(())
    }

    /// Atomically write a file that contains encrypted credentials with
    /// owner-only permissions on Unix. The temporary file is created with the
    /// restrictive mode before any bytes are written, then renamed into place.
    pub(super) async fn write_private_file_atomic(
        path: &std::path::Path,
        content: impl AsRef<[u8]>,
    ) -> Result<(), DesktopRepositoryError> {
        let parent = path.parent().ok_or_else(|| {
            DesktopRepositoryError::WriteError("path has no parent directory".into())
        })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;

        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| DesktopRepositoryError::WriteError("invalid file name".into()))?;
        let tmp_path = Self::unique_tmp_path(parent, file_name);
        let write_result = async {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let file = options
                .open(&tmp_path)
                .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
            let mut file = tokio::fs::File::from_std(file);
            use tokio::io::AsyncWriteExt;
            file.write_all(content.as_ref())
                .await
                .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
            file.sync_all()
                .await
                .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                tokio::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
                    .await
                    .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
            }
            drop(file);
            tokio::fs::rename(&tmp_path, path)
                .await
                .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
            Ok(())
        }
        .await;
        if write_result.is_err() {
            let _ = tokio::fs::remove_file(&tmp_path).await;
        }
        write_result
    }

    /// A unique temp path for an atomic write. Concurrent writers (including
    /// separate app processes sharing the data dir) each get their own file,
    /// so one writer's `rename` can never lose another writer's temp file.
    fn unique_tmp_path(parent: &std::path::Path, file_name: &str) -> PathBuf {
        let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        parent.join(format!(
            ".{file_name}.{}.{}.{}.tmp",
            std::process::id(),
            nanos,
            seq
        ))
    }

    pub(super) async fn save_json_file<T: Serialize + ?Sized>(
        &self,
        filename: &str,
        data: &T,
    ) -> Result<(), DesktopRepositoryError> {
        let _guard = self.write_lock.lock().await;
        let path = self.data_dir.join(filename);

        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| DesktopRepositoryError::WriteError(e.to_string()))?;
        }

        let content = serde_json::to_string_pretty(data)
            .map_err(|e| DesktopRepositoryError::ParseError(e.to_string()))?;

        Self::write_file_atomic(&path, content).await
    }

    pub async fn get_settings(&self) -> AppSettings {
        let cache = self.cache.read().await;
        cache.settings.clone()
    }

    pub async fn execution_settings(&self) -> datazen::settings::ExecutionSettings {
        self.cache.read().await.settings.shared_settings().execution
    }

    /// Synchronous settings snapshot for sync contexts (e.g. tray).
    /// Uses `try_read()` to avoid `block_on` which panics when nested in a
    /// Tokio runtime. Falls back to `AppSettings::default_for_first_run()` if
    /// the lock is contended.
    pub fn try_get_settings(&self) -> AppSettings {
        match self.cache.try_read() {
            Ok(cache) => cache.settings.clone(),
            Err(_) => {
                tracing::warn!("settings cache lock contended; returning default settings");
                AppSettings::default_for_first_run()
            }
        }
    }

    /// Atomically persist settings: acquire write lock, snapshot, write to disk,
    /// then release. This avoids a separate read-after-write cycle.
    pub async fn save_settings(&self, settings: AppSettings) -> Result<(), DesktopRepositoryError> {
        let snapshot = {
            let mut cache = self.cache.write().await;
            cache.settings = settings;
            cache.settings.clone()
        };

        self.save_json_file("settings.json", &snapshot).await
    }

    /// Read the shape-neutral settings projection for the module-owned
    /// settings repository boundary.
    pub async fn read_shared_settings(
        &self,
    ) -> Result<datazen::settings::SharedSettings, DesktopRepositoryError> {
        Ok(self.get_settings().await.shared_settings())
    }

    /// Atomically apply and persist the shape-neutral settings projection.
    /// Validation of enum values belongs to `datazen`; this method only
    /// preserves the desktop-only fields while writing the shared projection.
    pub async fn write_shared_settings(
        &self,
        settings: datazen::settings::SharedSettings,
    ) -> Result<datazen::settings::SharedSettings, DesktopRepositoryError> {
        let mut cache = self.cache.write().await;
        let mut next = cache.settings.clone();
        next.apply_shared_settings(settings)
            .map_err(DesktopRepositoryError::WriteError)?;
        self.save_json_file("settings.json", &next).await?;
        let result = next.shared_settings();
        cache.settings = next;
        Ok(result)
    }

    /// Read the host-owned full settings document without exposing `AppSettings`
    /// through the module crate.
    pub async fn read_app_settings_value(
        &self,
    ) -> Result<serde_json::Value, DesktopRepositoryError> {
        serde_json::to_value(self.get_settings().await)
            .map_err(|error| DesktopRepositoryError::ParseError(error.to_string()))
    }

    /// Parse and persist the host-owned full settings document, preserving the
    /// existing on-disk JSON format and atomic write behavior.
    pub async fn write_app_settings_value(
        &self,
        settings: serde_json::Value,
    ) -> Result<serde_json::Value, DesktopRepositoryError> {
        let settings: AppSettings = serde_json::from_value(settings)
            .map_err(|error| DesktopRepositoryError::ParseError(error.to_string()))?;
        self.save_settings(settings).await?;
        self.read_app_settings_value().await
    }
}

#[cfg(test)]
mod tests;

/// `JobFilter` 的组织维度必填在全仓的落点守卫（源码扫描，见文件头注释）。
#[cfg(test)]
#[path = "job_filter_scope_tests.rs"]
mod job_filter_scope_tests;

/// 只有 `#[ignore]` 的钥匙串用例才允许改钥匙串 env 的落点守卫（源码扫描）。
#[cfg(test)]
#[path = "key_backend_env_guard_tests.rs"]
mod key_backend_env_guard_tests;
