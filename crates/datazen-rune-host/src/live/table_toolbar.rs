//! Live table toolbar operations. Database reads and profile IO stay off the UI thread.

use super::{bound_structure, table_filters, LiveSession};
use crate::ai_profiles::NativeAiProfileStore;
use datazen::named_views::{
    NamedView as Record, NamedViewError, NamedViewIdMinter, NamedViewRepository, NamedViewScope,
    NamedViewService,
};
use datazen_ui_api::{
    native_table_toolbar::{NamedViewReply, NamedViewRequest},
    BuiltinLanguage, FilterCondition, NamedView, NativeStructureTarget,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const STALE: &str = "The selected relation is no longer current.";
const STORAGE: &str = "Could not read or update saved views.";

pub(super) fn background<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Option<mpsc::Receiver<Result<T, String>>> {
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("datazen-table-toolbar".into())
        .spawn(move || {
            let _ = send.send(job());
        })
        .ok()?;
    Some(receive)
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "The table toolbar worker is unavailable.".into())
}

fn still_current(session: &Mutex<LiveSession>, target: &NativeStructureTarget) -> bool {
    session
        .lock()
        .is_ok_and(|live| bound_structure::resolve(target, &live).is_some())
}

pub(super) fn smart_filter(
    session: Arc<Mutex<LiveSession>>,
    root: PathBuf,
    profiles: NativeAiProfileStore,
    target: NativeStructureTarget,
    prompt: String,
    language: BuiltinLanguage,
) -> Option<mpsc::Receiver<Result<Vec<FilterCondition>, String>>> {
    background(move || {
        const FAILED: &str =
            "The model could not generate a filter. Check your AI settings and try again.";
        let runtime = runtime()?;
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(45), async {
                let (route, driver, handle) = {
                    let live = session.lock().map_err(|_| STALE)?;
                    (
                        bound_structure::resolve(&target, &live).ok_or(STALE)?,
                        live.driver.clone().ok_or(STALE)?,
                        live.handle.clone().ok_or(STALE)?,
                    )
                };
                let (columns, _) = driver
                    .get_columns(
                        &handle,
                        &target.table,
                        &route.database,
                        route.schema.as_deref(),
                    )
                    .await
                    .map_err(|_| "Could not read the relation's columns.")?;
                if columns.is_empty() || !still_current(&session, &target) {
                    return Err(STALE.into());
                }

                use datazen::ai::{
                    prompt_resolver::PromptResolver, safety::redact_for_gate, AiProviderRegistry,
                };
                let model = profiles
                    .active_model_profile()
                    .ok()
                    .flatten()
                    .ok_or("Configure an active AI model in Settings.")?;
                let providers =
                    AiProviderRegistry::with_http_client(datazen::ai::http::HttpClient::desktop());
                providers.ensure_registered().await;
                let provider = providers.get(&model.provider_type).await.ok_or(FAILED)?;
                provider
                    .initialize(&(&model).into())
                    .await
                    .map_err(|_| FAILED)?;
                if !still_current(&session, &target) {
                    return Err(STALE.into());
                }

                // As in the desktop command, the provider gets column metadata and
                // the redacted question. It receives neither row values nor a SQL tool.
                let mut gate = model.safety_gate.clone();
                gate.redact_credentials = true;
                let question = redact_for_gate(&prompt, &gate);
                let resolver = PromptResolver::new(&root, None);
                let filters = datazen::ai::filter::parse_natural_language_filter(
                    provider.as_ref(),
                    &model.model,
                    &resolver,
                    driver.as_ref(),
                    question,
                    &columns,
                    language.code(),
                )
                .await
                .map_err(|_| FAILED)?;
                if !still_current(&session, &target) {
                    return Err(STALE.into());
                }
                table_filters::into_ui_conditions(filters).map_err(|_| FAILED.into())
            })
            .await
            .unwrap_or_else(|_| Err("The model timed out. Try again.".into()))
        })
    })
}

fn translate<A: serde::Serialize, B: serde::de::DeserializeOwned>(
    value: A,
) -> Result<B, serde_json::Error> {
    serde_json::to_value(value).and_then(serde_json::from_value)
}

pub(super) fn named_views(
    session: Arc<Mutex<LiveSession>>,
    root: PathBuf,
    target: NativeStructureTarget,
    request: NamedViewRequest,
) -> Option<mpsc::Receiver<Result<NamedViewReply, String>>> {
    background(move || {
        if !still_current(&session, &target) {
            return Err(STALE.into());
        }
        runtime()?.block_on(named_views_transaction(&session, &root, target, request))
    })
}

async fn named_views_transaction(
    session: &Mutex<LiveSession>,
    root: &Path,
    target: NativeStructureTarget,
    request: NamedViewRequest,
) -> Result<NamedViewReply, String> {
    let path = root.join("named_views.json");
    fs::create_dir_all(root).map_err(|_| STORAGE)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("named_views.lock"))
        .map_err(|_| STORAGE)?;
    lock.lock().map_err(|_| STORAGE)?;
    if !still_current(session, &target) {
        return Err(STALE.into());
    }
    let records = match read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| STORAGE)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Err(STORAGE.into()),
    };
    let repo = Arc::new(Transaction(Mutex::new(records)));
    let service = NamedViewService::new(repo.clone(), Arc::new(Minter));
    let scope = NamedViewScope {
        connection_id: target.connection.clone(),
        database: Some(target.database.clone()),
        schema: Some(target.schema.clone()),
        table: target.table.clone(),
    };
    let existing = service.list(Some(&scope)).await.map_err(message)?;
    let owns = |id: &str| existing.iter().any(|view| view.id == id);
    let now = chrono::Utc::now().to_rfc3339();
    let imported = match request {
        NamedViewRequest::List => {
            // This transaction owns the snapshot and holds the file lock.
            // Pure reads do not need to clone, filter, and sort it again.
            let views = translate(existing).map_err(|_| STORAGE)?;
            return Ok(NamedViewReply { views, imported: None });
        }
        NamedViewRequest::Save(view) => {
            if !view.id.is_empty() && !owns(&view.id) {
                return Err(STALE.into());
            }
            service
                .save(as_record(view, &scope, &now)?)
                .await
                .map_err(message)?;
            None
        }
        NamedViewRequest::RenameOverwriting { view, replaced_id } => {
            if view.id == replaced_id || !owns(&view.id) || !owns(&replaced_id) {
                return Err(STALE.into());
            }
            let original_id = view.id.clone();
            let mut view = as_record(view, &scope, &now)?;
            view.id = replaced_id;
            service.save(view).await.map_err(message)?;
            service.delete(&original_id).await.map_err(message)?;
            None
        }
        NamedViewRequest::Delete(id) => {
            if !owns(&id) {
                return Err(STALE.into());
            }
            service.delete(&id).await.map_err(message)?;
            None
        }
        NamedViewRequest::Import(source) => {
            let bytes = read(&source).map_err(|_| "Could not read the saved-view file.")?;
            let json =
                std::str::from_utf8(&bytes).map_err(|_| "The saved-view file is not UTF-8.")?;
            let file = datazen_ui_api::parse_named_view_export(json, &now)?;
            let mut taken =
                datazen_ui_api::ImportNames::new(existing.iter().map(|view| view.name.as_str()));
            let added = file.views.len();
            for mut view in file.views {
                view.id.clear();
                view.is_default = false;
                view.name = taken.reserve(&view.name);
                service
                    .save(as_record(view, &scope, &now)?)
                    .await
                    .map_err(message)?;
            }
            Some(added)
        }
        NamedViewRequest::Export(destination) => {
            let views: Vec<NamedView> = translate(existing).map_err(|_| STORAGE)?;
            let file = datazen_ui_api::build_named_view_export(&views, &now);
            let bytes = serde_json::to_vec_pretty(&file).map_err(|_| STORAGE)?;
            if !still_current(session, &target) {
                return Err(STALE.into());
            }
            if destination
                .canonicalize()
                .ok()
                .zip(path.canonicalize().ok())
                .is_some_and(|(destination, profile)| destination == profile)
            {
                return Err("Choose a destination outside the saved-view store.".into());
            }
            atomic_write(&destination, &bytes)
                .map_err(|_| "Could not save the saved-view file.")?;
            // Export did not mutate the snapshot; return the same typed views
            // that were serialized instead of reloading the in-memory store.
            return Ok(NamedViewReply { views, imported: None });
        }
    };
    // Only mutating requests reach here; an empty import is a no-op.
    if imported != Some(0) {
        if !still_current(session, &target) {
            return Err(STALE.into());
        }
        let records = repo.load_views().await.map_err(message)?;
        let bytes = serde_json::to_vec_pretty(&records).map_err(|_| STORAGE)?;
        atomic_write(&path, &bytes).map_err(|_| STORAGE)?;
    }
    let views =
        translate(service.list(Some(&scope)).await.map_err(message)?).map_err(|_| STORAGE)?;
    Ok(NamedViewReply { views, imported })
}

fn as_record(mut view: NamedView, scope: &NamedViewScope, now: &str) -> Result<Record, String> {
    view.scope = translate(scope).map_err(|_| STORAGE)?;
    if view.created_at.is_empty() {
        view.created_at = now.into();
    }
    translate(view).map_err(|_| "The saved view contains invalid settings.".into())
}

fn message(error: NamedViewError) -> String {
    match error {
        NamedViewError::NameExists { .. } => "A saved view with that name already exists.".into(),
        NamedViewError::Invalid(reason) => reason,
        _ => STORAGE.into(),
    }
}

fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("expected a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(std::io::Error::other("saved views file exceeds the limit"));
    }
    Ok(bytes)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(std::io::Error::other("saved views file exceeds the limit"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("missing parent"))?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    Ok(())
}

struct Transaction(Mutex<Vec<Record>>);

#[async_trait::async_trait]
impl NamedViewRepository for Transaction {
    async fn load_views(&self) -> Result<Vec<Record>, NamedViewError> {
        self.0
            .lock()
            .map(|views| views.clone())
            .map_err(|_| NamedViewError::Storage(STORAGE.into()))
    }

    async fn save_views(&self, views: &[Record]) -> Result<(), NamedViewError> {
        *self
            .0
            .lock()
            .map_err(|_| NamedViewError::Storage(STORAGE.into()))? = views.to_vec();
        Ok(())
    }
}

struct Minter;
impl NamedViewIdMinter for Minter {
    fn mint_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

#[cfg(test)]
mod tests;
