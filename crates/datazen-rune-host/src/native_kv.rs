//! Native KV jobs dispatch only fixed read and guarded edit operations on the live handle.
//! Key-value metadata/value replies must not pass through the tabular result sink.

use datazen_driver_bundle::key_value::{
    replies::{self, Preview},
    requests::{self as kv, call},
    slowlog, NAME as ENGINE,
};
use std::sync::{Arc, Mutex};

use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvChange, KvCollectionEdit, KvCreateKeyOutcome, KvDetail, KvPage, KvRead, KvReadKind, KvReply,
    KvSlowLogEntry, KvStringHex, KvTool, KvZipPatternPage, KV_EDIT_MAX_BYTES, KV_TTL_MAX_SECONDS,
};

use super::LiveSession;

#[path = "native_kv_collections.rs"]
mod collections;
#[path = "native_kv_hash.rs"]
mod hash;
#[path = "native_kv_members.rs"]
mod members;
#[path = "native_kv_pubsub_groups.rs"]
mod pubsub_groups;
#[path = "native_kv_stream_groups.rs"]
mod stream_groups;
#[path = "native_kv_tools.rs"]
mod tools;

#[derive(Default)]
pub(super) struct KvSessionState {
    pub db: u32,
    pub databases: Vec<u32>,
    pub cluster: bool,
    pub(super) typed_create_standalone: bool,
    pub monitor: Option<String>,
    pub(super) pubsub_groups: pubsub_groups::Groups,
    pub(super) search: Option<super::native_kv_string_search::LegacySearch>,
    pub(super) string_search_standalone: bool,
    pub(super) string_search: super::native_kv_string_search::Gate,
}

impl KvSessionState {
    pub(super) fn legacy_search_active(&self) -> bool {
        self.search.is_some()
    }

    pub fn new(db: u32, databases: Vec<u32>, cluster: bool) -> Self {
        Self {
            db,
            databases,
            cluster,
            ..Self::default()
        }
    }
}

pub(super) use datazen_driver_bundle::key_value::configured_route;
#[cfg(test)]
use datazen_driver_bundle::key_value::form_nodes as redis_form_nodes;

pub(super) fn apply_connection_options(
    config: &mut ConnectionConfig,
    settings: &datazen_ui_api::native_kv::KvConnectionOptions,
) -> Result<(), String> {
    use datazen_driver_bundle::key_value::{apply, Profile};
    apply(
        config,
        Profile {
            topology: settings.topology.label(),
            sentinel_master: &settings.sentinel_master,
            nodes: &settings.nodes,
            tls_ca: &settings.tls_ca,
            tls_cert: &settings.tls_cert,
            tls_key: &settings.tls_key,
            tls: settings.tls,
            read_only: settings.read_only,
        },
    )
}

/// Retire foreground capabilities before parking the actual socket. If any
/// remote cleanup is unconfirmed, the caller must disconnect, never reuse it.
pub(super) async fn pause_for_retention(live: &mut LiveSession) -> bool {
    let (Some(driver), Some(handle)) = (&live.driver, &live.handle) else {
        return false;
    };
    let state = &mut live.kv_state;
    let mut ok = super::native_kv_string_search::pause_slot(
        driver.as_ref(),
        handle,
        &mut state.string_search,
    )
    .await;
    if let Some(search) = state.search.take() {
        ok &= call(driver.as_ref(), handle, kv::abort_scan(&search.into_task()))
            .await
            .is_ok();
    }
    ok &= state.pubsub_groups.stop_all(driver.as_ref(), handle).await;
    if let Some(id) = state.monitor.take() {
        ok &= call(driver.as_ref(), handle, kv::monitor_stop(&id))
            .await
            .is_ok();
    }
    ok
}

pub(super) async fn release(previous: LiveSession) {
    let _ = release_confirmed(previous).await;
}

pub(super) async fn release_confirmed(previous: LiveSession) -> bool {
    let (Some(_), Some(driver), Some(handle)) =
        (previous.kv_epoch, previous.driver, previous.handle)
    else {
        return false;
    };
    let mut state = previous.kv_state;
    super::native_kv_string_search::close_slot(
        driver.as_ref(),
        &handle,
        std::mem::take(&mut state.string_search),
    )
    .await;
    tools::stop_owned(driver.as_ref(), &handle, state).await;
    driver.disconnect(handle).await.is_ok()
}

impl LiveSession {
    pub(super) fn has_kv_epoch(&self, id: &str, epoch: u32) -> bool {
        self.connection.as_deref() == Some(id) && self.kv_epoch == Some(epoch)
    }

    pub(super) fn has_kv_database(&self, id: &str, epoch: u32, db: u32) -> bool {
        self.has_kv_epoch(id, epoch) && self.kv_state.databases.contains(&db)
    }

    pub(super) fn owns_kv_handle(
        &self,
        request: &KvRead,
        db: u32,
        handle: &ConnectionHandle,
    ) -> bool {
        self.has_kv_database(&request.connection_id, request.session_generation, db)
            && self
                .handle
                .as_ref()
                .is_some_and(|active| active.id == handle.id && active.pool_id == handle.pool_id)
    }
}

pub(super) async fn close(live: &Arc<Mutex<LiveSession>>, id: &str, generation: u32) {
    let previous = {
        let Ok(mut session) = live.lock() else {
            return;
        };
        if !session.has_kv_epoch(id, generation) {
            return;
        }
        std::mem::take(&mut *session)
    };
    release(previous).await;
}

fn read_only() -> String {
    format!("This {ENGINE} connection is read only.")
}

fn stale(scope: &str) -> String {
    format!("This {ENGINE} {scope} is no longer active.")
}

pub(super) async fn read(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
) -> Result<KvReply, String> {
    let (driver, handle, writable, db, databases, cluster, typed_create_standalone) = {
        let session = live
            .lock()
            .map_err(|_| "The live session is unavailable.")?;
        if !session.has_kv_epoch(&request.connection_id, request.session_generation) {
            return Err(stale("session"));
        }
        if session.read_only && matches!(&request.kind, KvReadKind::Edit { .. }) {
            return Err(read_only());
        }
        let db = request.db_index.unwrap_or(session.kv_state.db);
        if !session.kv_state.databases.contains(&db) {
            return Err(format!("This {ENGINE} logical database is unavailable."));
        }
        (
            session
                .driver
                .clone()
                .ok_or_else(|| format!("The {ENGINE} driver is unavailable."))?,
            session
                .handle
                .clone()
                .ok_or_else(|| format!("The {ENGINE} session is closed."))?,
            !session.read_only,
            db,
            session.kv_state.databases.clone(),
            session.kv_state.cluster,
            session.kv_state.typed_create_standalone,
        )
    };
    // The connection can change while a driver read is pending. Recheck
    // ownership before returning either the result or the provider's error.
    let ensure_current = |scope: &str| -> Result<(), String> {
        let session = live
            .lock()
            .map_err(|_| "The live session is unavailable.")?;
        if !session.has_kv_database(&request.connection_id, request.session_generation, db) {
            return Err(stale(scope));
        }
        Ok(())
    };
    let require_database = |operation: &str| {
        if request.db_index == Some(db) {
            Ok(())
        } else {
            Err(format!("Open a {ENGINE} database before {operation}."))
        }
    };
    match &request.kind {
        KvReadKind::Scan {
            cursor,
            pattern,
            key_type,
            persistent,
        } => {
            if pattern.len() > 512 {
                return Err(format!("{ENGINE} key filter is too long."));
            }
            let scan = async {
                kv::scan_keys(db, *cursor, pattern, key_type.token(), *persistent)
                    .execute(driver.as_ref(), &handle)
                    .await
                    .map(|result| result.data)
                    .map_err(replies::scan_read_error)
            };
            // Overview bootstraps its database buttons without an attached DB pane.
            // Bound the caller wait, not the remote server command or session.
            let data = if cluster && request.db_index.is_none() {
                tokio::time::timeout(std::time::Duration::from_secs(5), scan)
                    .await
                    .map_err(|_| format!("{ENGINE} Cluster database discovery timed out. Check cluster availability and retry."))??
            } else {
                scan.await?
            };
            let mut page: KvPage = serde_json::from_value(data)
                .map_err(|_| format!("{ENGINE} returned an invalid scan page."))?;
            page.writable = writable;
            page.db_index = db;
            page.databases = databases;
            page.cluster = cluster;
            page.create_typed_keys = typed_create_standalone
                && writable
                && request.db_index == Some(db)
                && typed_create_capability(driver.as_ref(), &handle, db).await
                && typed_create_owner(live, request, &handle, db);
            Ok(KvReply::Page(page))
        }
        KvReadKind::ZipPatternPage { pattern, cursor } => {
            require_database("scanning a ZIP pattern")?;
            if pattern.is_empty() || pattern.len() > 512 {
                return Err(format!("Enter a {ENGINE} ZIP pattern of 1 to 512 bytes."));
            }
            let require_owner = || {
                let session = live
                    .lock()
                    .map_err(|_| "The live session is unavailable.")?;
                if !session.owns_kv_handle(request, db, &handle) {
                    return Err(stale("database"));
                }
                if session.kv_state.cluster || !session.kv_state.string_search_standalone {
                    return Err(format!(
                        "{ENGINE} ZIP pattern scanning requires standalone {ENGINE}."
                    ));
                }
                Ok(())
            };
            require_owner()?;
            let result = call(
                driver.as_ref(),
                &handle,
                kv::archive_page(db, pattern, *cursor),
            )
            .await;
            require_owner()?;
            let page: KvZipPatternPage = serde_json::from_value(result?)
                .map_err(|_| format!("{ENGINE} returned an invalid ZIP pattern page."))?;
            Ok(KvReply::ZipPatternPage(page))
        }
        KvReadKind::HashScan {
            key,
            cursor,
            pattern,
        } => {
            require_database("browsing Hash fields")?;
            let result = hash::scan(driver.as_ref(), &handle, db, key, *cursor, pattern).await;
            ensure_current("database")?;
            result.map(KvReply::HashScan)
        }
        KvReadKind::MemberScan {
            key,
            kind,
            cursor,
            pattern,
        } => {
            require_database("browsing members")?;
            let result =
                members::scan(driver.as_ref(), &handle, db, key, *kind, *cursor, pattern).await;
            ensure_current("database")?;
            result.map(KvReply::MemberScan)
        }
        KvReadKind::Folder {
            prefix,
            cursor,
            key_type,
        } => {
            if prefix.len() > 512 || prefix.chars().any(char::is_control) {
                return Err(format!(
                    "The {ENGINE} folder prefix is too long or contains control characters."
                ));
            }
            let page = call(
                driver.as_ref(),
                &handle,
                kv::folder(db, prefix, *cursor, key_type.token()),
            )
            .await?;
            serde_json::from_value(page)
                .map(KvReply::Folder)
                .map_err(|_| format!("{ENGINE} returned an invalid folder page."))
        }
        KvReadKind::Detail { key } => detail(driver.as_ref(), &handle, db, key)
            .await
            .map(KvReply::Detail),
        KvReadKind::OverviewDetail { key } => {
            if request.db_index != Some(db) || key.len() > 4096 {
                return Err(format!(
                    "This {ENGINE} Overview key or database is unavailable."
                ));
            }
            tokio::time::timeout(
                std::time::Duration::from_secs(6),
                detail(driver.as_ref(), &handle, db, key),
            )
            .await
            .map_err(|_| format!("{ENGINE} Overview detail timed out."))?
            .map(KvReply::Detail)
        }
        KvReadKind::OverviewRecent(_) => Err(format!(
            "Use the foreground {ENGINE} Overview request path."
        )),
        KvReadKind::ListPage { key, offset } => {
            require_database("browsing a List")?;
            let page = collections::list_page(driver.as_ref(), &handle, db, key, *offset).await;
            ensure_current("database")?;
            page.map(KvReply::ListPage)
        }
        KvReadKind::Edit { key, change } => edit(driver.as_ref(), &handle, db, key, change).await,
        KvReadKind::SlowLog => {
            require_database("reading the slow log")?;
            // SLOWLOG GET is server-wide; db identifies the pane, not a query filter.
            let result = kv::slow_log(slowlog::LIMIT)
                .execute(driver.as_ref(), &handle)
                .await;
            ensure_current("session")?;
            let data = result.map_err(slowlog::read_error)?.data;
            let entries = slowlog::decode(data)?
                .into_iter()
                .map(|entry| KvSlowLogEntry {
                    id: entry.id,
                    timestamp: entry.timestamp,
                    duration_us: entry.duration_us,
                    command: entry.command,
                    client_addr: entry.client_addr,
                })
                .collect();
            Ok(KvReply::SlowLog(entries))
        }
        KvReadKind::StreamGroups { key } => {
            require_database("reading stream groups")?;
            let result = kv::stream_groups(db, key)
                .execute(driver.as_ref(), &handle)
                .await;
            ensure_current("session")?;
            stream_groups::decode(result.map_err(stream_groups::read_error)?.data)
                .map(KvReply::StreamGroups)
        }
        KvReadKind::PubSubGroups { pane, action } => {
            pubsub_groups::run(live, request, &handle, driver.as_ref(), db, *pane, action)
                .await
                .map(KvReply::PubSubGroups)
        }
        KvReadKind::Tool(KvTool::CreateTypedKey { key, initial }) => {
            if !writable {
                return Err(read_only());
            }
            require_database("creating a key")?;
            if !initial.is_valid_for(key) {
                return Err("Enter a valid key and initial value.".into());
            }
            if !typed_create_standalone
                || !typed_create_capability(driver.as_ref(), &handle, db).await
            {
                return Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unsupported));
            }
            if !typed_create_owner(live, request, &handle, db) {
                return Err(stale("database"));
            }
            let data = kv::create_key(db, key, initial).execute(driver.as_ref(), &handle).await
                .map_err(|_| format!("{ENGINE} key creation failed before confirmation. Check the connection and write permissions."))?
                .data;
            // Even a confirmed completion must not update a replacement lease.
            if !typed_create_owner(live, request, &handle, db) {
                return Err(stale("database"));
            }
            use replies::CreateStatus;
            let outcome = match replies::creation(&data) {
                CreateStatus::Created => KvCreateKeyOutcome::Created,
                CreateStatus::AlreadyExists => KvCreateKeyOutcome::AlreadyExists,
                CreateStatus::Conflict => KvCreateKeyOutcome::Conflict,
                CreateStatus::Unsupported => KvCreateKeyOutcome::Unsupported,
                CreateStatus::Unknown => KvCreateKeyOutcome::Unknown,
            };
            Ok(KvReply::CreatedTypedKey(outcome))
        }
        KvReadKind::Tool(KvTool::Overview) => {
            tools::run_overview(driver.as_ref(), &handle, db, cluster)
                .await
                .map(KvReply::Overview)
        }
        KvReadKind::Tool(op @ (KvTool::Console(_) | KvTool::ConsoleBatch(_))) => {
            tools::run_console(driver.as_ref(), &handle, db, op)
                .await
                .map(KvReply::Console)
        }
        KvReadKind::Tool(
            op @ (KvTool::SearchStart { .. } | KvTool::SearchNext | KvTool::SearchStop),
        ) => {
            let output =
                super::native_kv_string_search::run_legacy(live, request, db, op, driver, handle)
                    .await?;
            let output = match output {
                Some((more, data)) => {
                    let prefix = if more {
                        "More batches are available."
                    } else {
                        "Value search finished."
                    };
                    format!("{prefix}\n{}", tools::json_output(&data))
                }
                None => "Value search stopped.".into(),
            };
            Ok(KvReply::Tool(output))
        }
        KvReadKind::Tool(op) => {
            tools::run(live, driver.as_ref(), &handle, db, writable, cluster, op)
                .await
                .map(KvReply::Tool)
        }
    }
}

// This is an in-process driver capability check; it never submits a server
// command. The same live driver check also protects the submission route.
async fn typed_create_capability(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
) -> bool {
    kv::can_create_key(db)
        .execute(driver, handle)
        .await
        .is_ok_and(|result| replies::can_create(&result.data))
}

fn typed_create_owner(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
    handle: &ConnectionHandle,
    db: u32,
) -> bool {
    request.db_index == Some(db)
        && live.lock().is_ok_and(|session| {
            !session.read_only
                && session.kv_state.typed_create_standalone
                && session.owns_kv_handle(request, db, handle)
        })
}

async fn detail(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
) -> Result<KvDetail, String> {
    let data = call(driver, handle, kv::key_detail(db, key)).await?;
    let (key_type, ttl, content) = replies::preview(data, key)?;
    let mut string_hex = None;
    let mut string_edit = None;
    let mut hash_fields = Vec::new();
    let mut collection_edits = Vec::new();
    let mut collection_preview = None;
    let mut list_has_next = false;
    let preview = match content {
        Preview::Missing => "This key no longer exists.".to_owned(),
        Preview::Truncated => "Value exceeds the driver's preview limit.".to_owned(),
        Preview::String { bytes, encoded } => {
            string_hex = Some(KvStringHex::from_bytes(&bytes));
            match std::str::from_utf8(&bytes) {
                Ok(value) => {
                    if editable(value) {
                        string_edit = Some(value.to_owned());
                    }
                    clip(value)
                }
                Err(_) => format!(
                    "Binary string ({} bytes); base64: {}",
                    bytes.len(),
                    clip(&encoded)
                ),
            }
        }
        Preview::Hash => {
            collection_edits.push((
                "Add field as field=value".into(),
                KvCollectionEdit::HashAdd,
                String::new(),
            ));
            let page = hash::scan(driver, handle, db, key, 0, "").await?;
            collection_preview = Some(hash::preview(&page));
            hash_fields = page
                .rows
                .iter()
                .take(16)
                .filter(|(field, value)| editable(field) && editable(value))
                .cloned()
                .collect();
            for (field, previous) in &hash_fields {
                collection_edits.push((
                    format!("Remove Hash field {} (type REMOVE)", clip(field)),
                    KvCollectionEdit::HashRemove {
                        field: field.clone(),
                        previous: previous.clone(),
                    },
                    String::new(),
                ));
            }
            // Display is typed; exact original values remain separate for CAS.
            String::new()
        }
        Preview::Collection(kind) => {
            let (data, edits, typed, has_next) =
                collections::preview(driver, handle, db, key, kind).await?;
            collection_edits = edits;
            collection_preview = typed;
            list_has_next = has_next;
            data
        }
        Preview::Unsupported => format!("This {ENGINE} key type has no value preview."),
    };
    Ok(KvDetail {
        key_type,
        ttl,
        preview,
        string_edit,
        string_hex,
        list_has_next,
        collection_preview,
        hash_fields,
        collection_edits,
    })
}

fn clip(value: &str) -> String {
    clip_chars(value, 2048, "… [preview truncated]")
}

fn clip_chars(value: &str, limit: usize, suffix: &str) -> String {
    match value.char_indices().nth(limit) {
        Some((end, _)) => format!("{}{suffix}", &value[..end]),
        None => value.to_owned(),
    }
}

fn editable(value: &str) -> bool {
    value.len() <= KV_EDIT_MAX_BYTES && !value.contains(['\r', '\n', '\0'])
}

async fn edit(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
    change: &KvChange,
) -> Result<KvReply, String> {
    let request = match change {
        KvChange::String { expected, value } if editable(expected) && editable(value) => {
            kv::replace_string(db, key, expected, value)
        }
        KvChange::Hash {
            field,
            expected,
            value,
        } if editable(field) && editable(expected) && editable(value) => {
            kv::replace_hash_field(db, key, field, expected, value)
        }
        KvChange::Collection {
            target,
            expected,
            value,
        } if editable(expected) && editable(value) => {
            collections::edit_args(db, key, target, expected, value)?
        }
        KvChange::Ttl {
            expected_type,
            seconds,
        } if *seconds == -1 || (1..=KV_TTL_MAX_SECONDS).contains(seconds) => {
            kv::replace_ttl(db, key, expected_type, *seconds)
        }
        _ => return Err("The edit exceeds the supported value or TTL limits.".into()),
    };
    match kv::confirm_edit(driver, handle, request).await? {
        true => Ok(KvReply::Edited),
        false if matches!(change, KvChange::Collection { target:
            KvCollectionEdit::HashRemove { .. } | KvCollectionEdit::ListRemoveHead(_)
            | KvCollectionEdit::SetRemove(_) | KvCollectionEdit::SortedSetRemove { .. }, .. }) =>
            Err("The entry changed or is the last one. Reload it, or explicitly delete the entire key.".into()),
        false => Err(
            format!("The key or value changed on {ENGINE}. Discard the draft and reload before editing again."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_form_validates_and_deduplicates_advanced_nodes() {
        assert_eq!(
            redis_form_nodes("a:1, [::1]:6379, a:1").unwrap(),
            ["a:1", "[::1]:6379"]
        );
        for address in ["redis://a:1", "a:0", "a:65536", "::1:6379", "user@a:6379"] {
            assert!(redis_form_nodes(address).is_err(), "{address}");
        }
    }

    #[test]
    fn retained_handle_requires_the_original_epoch_database_and_both_handle_ids() {
        let handle = ConnectionHandle {
            id: "active".into(),
            pool_id: "pool".into(),
        };
        let mut session = LiveSession {
            generation: 9,
            kv_epoch: Some(3),
            connection: Some("profile".into()),
            handle: Some(handle.clone()),
            kv_state: KvSessionState::new(0, vec![0, 2], false),
            ..LiveSession::default()
        };
        let mut request = KvRead {
            connection_id: "profile".into(),
            session_generation: 3,
            request_id: 1,
            db_index: Some(2),
            kind: KvReadKind::Detail { key: "k".into() },
        };
        assert!(session.owns_kv_handle(&request, 2, &handle));
        assert!(!session.owns_kv_handle(&request, 1, &handle));
        assert!(!session.has_kv_epoch("other", 3));
        request.session_generation = session.generation;
        assert!(!session.owns_kv_handle(&request, 2, &handle));
        request.session_generation = 3;
        let mut other = handle.clone();
        other.pool_id.push('2');
        assert!(!session.owns_kv_handle(&request, 2, &other));
        other = handle.clone();
        other.id.push('2');
        assert!(!session.owns_kv_handle(&request, 2, &other));
        session.handle = None;
        assert!(!session.owns_kv_handle(&request, 2, &handle));
    }

    #[test]
    fn write_is_rejected_before_contacting_a_read_only_or_stale_session() {
        let live = Arc::new(Mutex::new(LiveSession {
            kv_epoch: Some(3),
            connection: Some("profile".into()),
            read_only: true,
            ..LiveSession::default()
        }));
        let mut request = KvRead {
            connection_id: "profile".into(),
            session_generation: 3,
            request_id: 1,
            db_index: None,
            kind: KvReadKind::Edit {
                key: "key".into(),
                change: KvChange::Ttl {
                    expected_type: "string".into(),
                    seconds: -1,
                },
            },
        };
        let error = futures_executor::block_on(read(&live, &request)).expect_err("read only");
        assert!(error.contains("read only"));
        request.session_generation = 2;
        let error = futures_executor::block_on(read(&live, &request)).expect_err("stale epoch");
        assert!(error.contains("no longer active"));
    }
}
