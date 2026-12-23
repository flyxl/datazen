//! Native KV jobs dispatch only fixed read and guarded edit operations on the live handle.
//! Redis metadata/value replies must not pass through the tabular result sink.

use std::sync::{Arc, Mutex};

use base64::{engine::general_purpose::STANDARD, Engine};
use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver, DriverError};
use datazen_ui_api::native_kv::{
    KvChange, KvCollectionEdit, KvCreateKeyOutcome, KvDetail, KvPage, KvRead, KvReadKind, KvReply,
    KvStringHex, KvTool, KvZipPatternPage, KV_EDIT_MAX_BYTES, KV_TTL_MAX_SECONDS,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::LiveSession;

#[path = "native_kv_collections.rs"]
mod collections;
#[path = "native_kv_hash.rs"]
mod hash;
#[path = "native_kv_members.rs"]
mod members;
#[path = "native_kv_pubsub_groups.rs"]
mod pubsub_groups;
#[path = "native_kv_slowlog.rs"]
mod slowlog;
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

pub(super) fn configured_route(config: &ConnectionConfig) -> Result<(bool, u32), String> {
    let topology = config.options.as_ref().and_then(|o| o.get("topology"));
    let cluster = match topology {
        None => false,
        Some(tag) => match tag.as_str() {
            Some("standalone" | "sentinel") => false,
            Some("cluster") => true,
            _ => return Err("Unknown Redis connection topology.".into()),
        },
    };
    let name = config.database.as_deref().unwrap_or("").trim();
    let db = if name.is_empty() {
        0
    } else {
        name.strip_prefix("db")
            .unwrap_or(name)
            .parse::<u32>()
            .map_err(|_| "Invalid Redis database index.")?
    };
    if cluster && db != 0 {
        return Err("Redis Cluster uses DB 0 only.".into());
    }
    Ok((cluster, db))
}

pub(super) fn apply_connection_options(
    config: &mut ConnectionConfig,
    settings: &datazen_ui_api::native_kv::RedisConnectionOptions,
) -> Result<(), String> {
    use datazen_ui_api::native_kv::RedisTopology;
    if config.database_type != "redis" {
        return Err("Redis options require a Redis connection.".into());
    }
    let mut options = serde_json::Map::new();
    options.insert("topology".into(), json!(settings.topology.label()));
    if settings.topology != RedisTopology::Standalone {
        let nodes = redis_form_nodes(&settings.nodes)?;
        if settings.topology == RedisTopology::Sentinel {
            let master = settings.sentinel_master.trim();
            if master.is_empty() || master.len() > 128 || master.chars().any(char::is_whitespace) {
                return Err("Enter a Sentinel master name without spaces.".into());
            }
            let nodes = if nodes.is_empty() {
                let host = config
                    .host
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or("Enter the Sentinel address.")?;
                let port = config.port.unwrap_or(26379);
                vec![format!("{host}:{port}")]
            } else {
                nodes
            };
            options.insert("sentinelNodes".into(), json!(nodes));
            options.insert("sentinelMasterName".into(), json!(master));
        } else if !nodes.is_empty() {
            options.insert("clusterNodes".into(), json!(nodes));
        }
    }
    config.read_only = settings.read_only;
    if settings.tls {
        let ca = settings.tls_ca.trim();
        let cert = settings.tls_cert.trim();
        let key = settings.tls_key.trim();
        if cert.is_empty() != key.is_empty() {
            return Err("Provide both the Redis client certificate and its private key.".into());
        }
        let mut tls = serde_json::Map::new();
        tls.insert("enabled".into(), json!(true));
        for (name, path) in [("caPath", ca), ("certPath", cert), ("keyPath", key)] {
            if path.len() > 4096 || path.chars().any(char::is_control) {
                return Err("Enter a valid TLS file path.".into());
            }
            if !path.is_empty() {
                tls.insert(name.into(), json!(path));
            }
        }
        options.insert("tls".into(), json!(tls));
        config.ssl_mode = datazen_driver_api::SslMode::VerifyFull;
    }
    config.options = Some(options);
    configured_route(config)?;
    Ok(())
}

fn redis_form_nodes(input: &str) -> Result<Vec<String>, String> {
    let error =
        || String::from("Enter up to eight node addresses as host:port, separated by commas.");
    let mut nodes = Vec::new();
    for address in input
        .split(',')
        .map(str::trim)
        .filter(|address| !address.is_empty())
    {
        let (host, port) = address.rsplit_once(':').ok_or_else(error)?;
        let domain = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        let ipv6 = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
        if (!domain && !ipv6)
            || host.len() > 253
            || port.parse::<u16>().map_or(true, |port| port == 0)
        {
            return Err(error());
        }
        if !nodes.iter().any(|node| node == address) {
            if nodes.len() == 8 {
                return Err(error());
            }
            nodes.push(address.to_owned());
        }
    }
    Ok(nodes)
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
        ok &= call(
            driver.as_ref(),
            handle,
            "scan_abort",
            json!({"taskId":search.into_task()}),
        )
        .await
        .is_ok();
    }
    ok &= state.pubsub_groups.stop_all(driver.as_ref(), handle).await;
    if let Some(id) = state.monitor.take() {
        ok &= call(
            driver.as_ref(),
            handle,
            "monitor_stop",
            json!({"monitorId":id}),
        )
        .await
        .is_ok();
    }
    ok
}

pub(super) async fn release(previous: LiveSession) {
    let _ = release_confirmed(previous).await;
}

pub(super) async fn release_confirmed(previous: LiveSession) -> bool {
    let (Some(_), Some(driver), Some(handle)) = (previous.kv, previous.driver, previous.handle)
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

pub(super) async fn close(live: &Arc<Mutex<LiveSession>>, id: &str, generation: u32) {
    let previous = {
        let Ok(mut session) = live.lock() else {
            return;
        };
        if session.connection.as_deref() != Some(id)
            || session.kv.map(|(_, epoch)| epoch) != Some(generation)
        {
            return;
        }
        std::mem::take(&mut *session)
    };
    release(previous).await;
}

pub(super) async fn read(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
) -> Result<KvReply, String> {
    let (driver, handle, writable, db, databases, cluster, typed_create_standalone) = {
        let session = live
            .lock()
            .map_err(|_| "The live session is unavailable.")?;
        if session.connection.as_deref() != Some(request.connection_id.as_str())
            || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
        {
            return Err("This Redis session is no longer active.".into());
        }
        if session.read_only && matches!(&request.kind, KvReadKind::Edit { .. }) {
            return Err("This Redis connection is read only.".into());
        }
        let db = request.db_index.unwrap_or(session.kv_state.db);
        if !session.kv_state.databases.contains(&db) {
            return Err("This Redis logical database is unavailable.".into());
        }
        (
            session
                .driver
                .clone()
                .ok_or("The Redis driver is unavailable.")?,
            session
                .handle
                .clone()
                .ok_or("The Redis session is closed.")?,
            !session.read_only,
            db,
            session.kv_state.databases.clone(),
            session.kv_state.cluster,
            session.kv_state.typed_create_standalone,
        )
    };
    match &request.kind {
        KvReadKind::Scan {
            cursor,
            pattern,
            key_type,
            persistent,
        } => {
            if pattern.len() > 512 {
                return Err("Redis key filter is too long.".into());
            }
            let scan = async {
                driver
                    .execute_command(
                        &handle,
                        "scan_keys",
                        json!({ "dbIndex": db, "cursor": cursor, "pattern": pattern, "count": 32, "budget": 32, "keyType": key_type.token(), "noTtlOnly": persistent }),
                    )
                    .await
                    .map(|result| result.data)
                    .map_err(scan_read_error)
            };
            // Overview bootstraps its database buttons without an attached DB pane.
            // Bound the caller wait, not the Redis server command or session.
            let data = if cluster && request.db_index.is_none() {
                tokio::time::timeout(std::time::Duration::from_secs(5), scan)
                    .await
                    .map_err(|_| "Redis Cluster database discovery timed out. Check cluster availability and retry.")??
            } else {
                scan.await?
            };
            let mut page: KvPage =
                serde_json::from_value(data).map_err(|_| "Redis returned an invalid scan page.")?;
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
            if request.db_index != Some(db) {
                return Err("Open a Redis database before scanning a ZIP pattern.".into());
            }
            if pattern.is_empty() || pattern.len() > 512 {
                return Err("Enter a Redis ZIP pattern of 1 to 512 bytes.".into());
            }
            let require_owner = || {
                let session = live
                    .lock()
                    .map_err(|_| "The live session is unavailable.")?;
                if session.connection.as_deref() != Some(request.connection_id.as_str())
                    || session.kv.map(|(_, generation)| generation)
                        != Some(request.session_generation)
                    || !session.kv_state.databases.contains(&db)
                    || !session.handle.as_ref().is_some_and(|active| {
                        active.id == handle.id && active.pool_id == handle.pool_id
                    })
                {
                    return Err("This Redis database is no longer active.");
                }
                if session.kv_state.cluster || !session.kv_state.string_search_standalone {
                    return Err("Redis ZIP pattern scanning requires standalone Redis.");
                }
                Ok(())
            };
            require_owner()?;
            let result = call(
                driver.as_ref(),
                &handle,
                "native_zip_pattern_page",
                json!({"dbIndex": db, "pattern": pattern, "cursor": cursor}),
            )
            .await;
            require_owner()?;
            let page: KvZipPatternPage = serde_json::from_value(result?)
                .map_err(|_| "Redis returned an invalid ZIP pattern page.")?;
            Ok(KvReply::ZipPatternPage(page))
        }
        KvReadKind::HashScan {
            key,
            cursor,
            pattern,
        } => {
            if request.db_index != Some(db) {
                return Err("Open a Redis database before browsing Hash fields.".into());
            }
            let result = hash::scan(driver.as_ref(), &handle, db, key, *cursor, pattern).await;
            let session = live
                .lock()
                .map_err(|_| "The live session is unavailable.")?;
            if session.connection.as_deref() != Some(request.connection_id.as_str())
                || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
                || !session.kv_state.databases.contains(&db)
            {
                return Err("This Redis database is no longer active.".into());
            }
            result.map(KvReply::HashScan)
        }
        KvReadKind::MemberScan {
            key,
            kind,
            cursor,
            pattern,
        } => {
            if request.db_index != Some(db) {
                return Err("Open a Redis database before browsing members.".into());
            }
            let result =
                members::scan(driver.as_ref(), &handle, db, key, *kind, *cursor, pattern).await;
            let session = live
                .lock()
                .map_err(|_| "The live session is unavailable.")?;
            if session.connection.as_deref() != Some(request.connection_id.as_str())
                || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
                || !session.kv_state.databases.contains(&db)
            {
                return Err("This Redis database is no longer active.".into());
            }
            result.map(KvReply::MemberScan)
        }
        KvReadKind::Folder {
            prefix,
            cursor,
            key_type,
        } => {
            if prefix.len() > 512 || prefix.chars().any(char::is_control) {
                return Err(
                    "The Redis folder prefix is too long or contains control characters.".into(),
                );
            }
            let page = call(driver.as_ref(), &handle, "list_children", json!({
                "dbIndex":db,"prefix":prefix,"cursor":cursor,"keyType":key_type.token(),"count":32,"budget":128,"sep":":"
            })).await?;
            serde_json::from_value(page)
                .map(KvReply::Folder)
                .map_err(|_| "Redis returned an invalid folder page.".into())
        }
        KvReadKind::Detail { key } => detail(driver.as_ref(), &handle, db, key)
            .await
            .map(KvReply::Detail),
        KvReadKind::OverviewDetail { key } => {
            if request.db_index != Some(db) || key.len() > 4096 {
                return Err("This Redis Overview key or database is unavailable.".into());
            }
            tokio::time::timeout(
                std::time::Duration::from_secs(6),
                detail(driver.as_ref(), &handle, db, key),
            )
            .await
            .map_err(|_| "Redis Overview detail timed out.")?
            .map(KvReply::Detail)
        }
        KvReadKind::OverviewRecent(_) => {
            Err("Use the foreground Redis Overview request path.".into())
        }
        KvReadKind::ListPage { key, offset } => {
            if request.db_index != Some(db) {
                return Err("Open a Redis database before browsing a List.".into());
            }
            let page = collections::list_page(driver.as_ref(), &handle, db, key, *offset).await;
            let session = live
                .lock()
                .map_err(|_| "The live session is unavailable.")?;
            if session.connection.as_deref() != Some(request.connection_id.as_str())
                || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
                || !session.kv_state.databases.contains(&db)
            {
                return Err("This Redis database is no longer active.".into());
            }
            page.map(KvReply::ListPage)
        }
        KvReadKind::Edit { key, change } => edit(driver.as_ref(), &handle, db, key, change).await,
        KvReadKind::SlowLog => {
            if request.db_index != Some(db) {
                return Err("Open a Redis database before reading the slow log.".into());
            }
            // SLOWLOG GET is server-wide; db identifies the pane, not a query filter.
            let result = driver
                .execute_command(&handle, "slowlog_get", json!({"count": slowlog::LIMIT}))
                .await;
            let session = live
                .lock()
                .map_err(|_| "The live session is unavailable.")?;
            if session.connection.as_deref() != Some(request.connection_id.as_str())
                || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
                || !session.kv_state.databases.contains(&db)
            {
                return Err("This Redis session is no longer active.".into());
            }
            drop(session);
            let data = result.map_err(slowlog::read_error)?.data;
            slowlog::decode(data).map(KvReply::SlowLog)
        }
        KvReadKind::StreamGroups { key } => {
            if request.db_index != Some(db) {
                return Err("Open a Redis database before reading stream groups.".into());
            }
            let result = driver
                .execute_command(&handle, "xinfo_groups", json!({"dbIndex":db,"key":key}))
                .await;
            let session = live
                .lock()
                .map_err(|_| "The live session is unavailable.")?;
            if session.connection.as_deref() != Some(request.connection_id.as_str())
                || session.kv.map(|(_, generation)| generation) != Some(request.session_generation)
                || !session.kv_state.databases.contains(&db)
            {
                return Err("This Redis session is no longer active.".into());
            }
            drop(session);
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
                return Err("This Redis connection is read only.".into());
            }
            if request.db_index != Some(db) {
                return Err("Open a Redis database before creating a key.".into());
            }
            if !initial.is_valid_for(key) {
                return Err("Enter a valid key and initial value.".into());
            }
            if !typed_create_standalone
                || !typed_create_capability(driver.as_ref(), &handle, db).await
            {
                return Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unsupported));
            }
            if !typed_create_owner(live, request, &handle, db) {
                return Err("This Redis database is no longer active.".into());
            }
            let data = driver.execute_command(&handle, "create_key_typed",
                json!({"dbIndex": db, "key": key, "initial": initial})).await
                .map_err(|_| "Redis key creation failed before confirmation. Check the connection and write permissions.")?
                .data;
            // Even a confirmed completion must not update a replacement lease.
            if !typed_create_owner(live, request, &handle, db) {
                return Err("This Redis database is no longer active.".into());
            }
            let outcome = match data.get("status").and_then(Value::as_str) {
                Some("created") => KvCreateKeyOutcome::Created,
                Some("alreadyExists") => KvCreateKeyOutcome::AlreadyExists,
                Some("conflict") => KvCreateKeyOutcome::Conflict,
                Some("unsupported") => KvCreateKeyOutcome::Unsupported,
                _ => KvCreateKeyOutcome::Unknown,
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

// This is an in-process driver capability check; it never submits a Redis
// command. The same live driver check also protects the submission route.
async fn typed_create_capability(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
) -> bool {
    driver
        .execute_command(
            handle,
            "create_key_typed_capability",
            json!({"dbIndex": db}),
        )
        .await
        .ok()
        .and_then(|result| result.data.get("supported").and_then(Value::as_bool))
        == Some(true)
}

fn typed_create_owner(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
    handle: &ConnectionHandle,
    db: u32,
) -> bool {
    request.db_index == Some(db)
        && live.lock().is_ok_and(|session| {
            session.connection.as_deref() == Some(request.connection_id.as_str())
                && session.kv.map(|(_, generation)| generation) == Some(request.session_generation)
                && !session.read_only
                && session.kv_state.typed_create_standalone
                && session.kv_state.databases.contains(&db)
                && session.handle.as_ref().is_some_and(|active| {
                    active.id == handle.id && active.pool_id == handle.pool_id
                })
        })
}

// The static read allowlist is the access policy for this slice. Driver errors
// may contain user keys/values, so only the operation is reported to the UI.
fn scan_read_error(error: DriverError) -> String {
    match error {
        DriverError::SessionLost =>
            "Redis Sentinel connection was lost. Use Disconnect, reconnect this profile, then reopen this database.".into(),
        _ => "Redis scan_keys failed. Check the connection and read permissions.".into(),
    }
}

async fn call(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    command: &'static str,
    args: Value,
) -> Result<Value, String> {
    driver
        .execute_command(handle, command, args)
        .await
        .map(|result| result.data)
        .map_err(|_| format!("Redis {command} failed. Check the connection and read permissions."))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValueFrame {
    key: String,
    key_type: String,
    ttl: i64,
    raw_b64: Option<String>,
    truncated: bool,
}

async fn detail(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    db: u32,
    key: &str,
) -> Result<KvDetail, String> {
    let data = call(
        driver,
        handle,
        "get_key_raw",
        json!({ "dbIndex": db, "key": key }),
    )
    .await?;
    let frame: ValueFrame =
        serde_json::from_value(data).map_err(|_| "Redis returned an invalid key detail.")?;
    if frame.key != key {
        return Err("Redis returned detail for a different key.".into());
    }
    let mut string_hex = None;
    let mut string_edit = None;
    let mut hash_fields = Vec::new();
    let mut collection_edits = Vec::new();
    let mut collection_preview = None;
    let mut list_has_next = false;
    let preview = match frame.key_type.as_str() {
        _ if frame.ttl == -2 => "This key no longer exists.".to_owned(),
        "string" if frame.truncated => "Value exceeds the driver's preview limit.".to_owned(),
        "string" => {
            let data = frame
                .raw_b64
                .as_deref()
                .ok_or("Redis returned no string bytes.")?;
            let bytes = STANDARD
                .decode(data)
                .map_err(|_| "Redis returned invalid string bytes.")?;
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
                    clip(data)
                ),
            }
        }
        "hash" => {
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
        "list" | "set" | "zset" | "stream" | "ReJSON-RL" => {
            let (data, edits, typed, has_next) =
                collections::preview(driver, handle, db, key, &frame.key_type).await?;
            collection_edits = edits;
            collection_preview = typed;
            list_has_next = has_next;
            data
        }
        _ => "This Redis key type has no value preview.".into(),
    };
    Ok(KvDetail {
        key_type: frame.key_type,
        ttl: frame.ttl,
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
    const MAX: usize = 2048;
    let mut chars = value.chars();
    let mut preview: String = chars.by_ref().take(MAX).collect();
    if chars.next().is_some() {
        preview.push_str("… [preview truncated]");
    }
    preview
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
    let (command, args) = match change {
        KvChange::String { expected, value } if editable(expected) && editable(value) => (
            "set_string",
            json!({"dbIndex": db, "key": key, "expectedValue": expected, "value": value}),
        ),
        KvChange::Hash {
            field,
            expected,
            value,
        } if editable(field) && editable(expected) && editable(value) => (
            "hash_set",
            json!({"dbIndex": db, "key": key, "field": field, "expectedValue": expected, "value": value}),
        ),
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
        } if *seconds == -1 || (1..=KV_TTL_MAX_SECONDS).contains(seconds) => (
            "set_ttl",
            json!({"dbIndex": db, "key": key, "expectedType": expected_type, "ttlSeconds": seconds}),
        ),
        _ => return Err("The edit exceeds the supported value or TTL limits.".into()),
    };
    let result = call(driver, handle, command, args).await.map_err(|_| {
        "Redis did not confirm the edit. Check the connection, write permissions, and EVAL support; refresh before retrying.".to_owned()
    })?;
    match result["applied"].as_bool() {
        Some(true) => Ok(KvReply::Edited),
        Some(false) if matches!(change, KvChange::Collection { target:
            KvCollectionEdit::HashRemove { .. } | KvCollectionEdit::ListRemoveHead(_)
            | KvCollectionEdit::SetRemove(_) | KvCollectionEdit::SortedSetRemove { .. }, .. }) =>
            Err("The entry changed or is the last one. Reload it, or explicitly delete the entire key.".into()),
        Some(false) => Err(
            "The key or value changed on Redis. Discard the draft and reload before editing again."
                .into(),
        ),
        None => Err("Redis did not confirm the edit. Refresh before retrying.".into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scan_session_loss_has_manual_recovery_hint_and_other_errors_stay_redacted() {
        use super::{scan_read_error, DriverError};

        let hint = scan_read_error(DriverError::SessionLost);
        assert!(hint.contains("Use Disconnect, reconnect this profile, then reopen this database."));
        for error in [
            DriverError::QueryFailed("private synthetic ACL diagnostic".into()),
            DriverError::QueryFailed("Broken pipe string is not a typed disconnect".into()),
            DriverError::ConnectionTimeout,
        ] {
            assert_eq!(
                scan_read_error(error),
                "Redis scan_keys failed. Check the connection and read permissions."
            );
        }
    }
    use super::*;
    use datazen_ui_api::native_kv::NativeKvDriver;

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
    fn write_is_rejected_before_contacting_a_read_only_or_stale_session() {
        let live = Arc::new(Mutex::new(LiveSession {
            kv: Some((NativeKvDriver::Redis, 3)),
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
