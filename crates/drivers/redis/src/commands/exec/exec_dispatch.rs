//! Redis command match dispatch — extracted from the `include!` anti-pattern.

use datazen_driver_api::{CommandResult, ConnectionHandle, DriverError};
use serde_json::Value as JsonValue;

use crate::ops::io::RestoreKeyEntry;
use crate::ops::ZsetMember;
use crate::RedisDriver;

fn req_str<'a>(input: &'a JsonValue, field: &str) -> Result<&'a str, DriverError> {
    input
        .get(field)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| DriverError::InvalidConfig(format!("command input requires '{field}'")))
}

fn opt_str<'a>(input: &'a JsonValue, field: &str) -> Option<&'a str> {
    input
        .get(field)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
}

fn strict_member_scan_input(input: &JsonValue) -> Result<(u64, Option<&str>), DriverError> {
    use crate::ops::member_scan::COUNT;

    let cursor = input
        .get("cursor")
        .and_then(JsonValue::as_u64)
        .ok_or_else(|| {
            DriverError::InvalidConfig("Member scan requires an unsigned cursor.".into())
        })?;
    if input
        .get("count")
        .is_some_and(|count| count.as_u64() != Some(u64::from(COUNT)))
    {
        return Err(DriverError::InvalidConfig(
            "Member scan uses a fixed count.".into(),
        ));
    }
    let pattern =
        match input
            .get("matchPattern")
            .or_else(|| input.get("match_pattern"))
        {
            Some(value) => Some(value.as_str().filter(|text| text.len() <= 512).ok_or_else(
                || {
                    DriverError::InvalidConfig(
                        "Member scan pattern must be at most 512 bytes.".into(),
                    )
                },
            )?),
            None => None,
        }
        .filter(|text| !text.is_empty());
    Ok((cursor, pattern))
}

fn req_i64(input: &JsonValue, field: &str) -> Result<i64, DriverError> {
    input.get(field).and_then(JsonValue::as_i64).ok_or_else(|| {
        DriverError::InvalidConfig(format!("command input requires integer '{field}'"))
    })
}

fn req_bool(input: &JsonValue, field: &str) -> Result<bool, DriverError> {
    input
        .get(field)
        .and_then(JsonValue::as_bool)
        .ok_or_else(|| {
            DriverError::InvalidConfig(format!("command input requires boolean '{field}'"))
        })
}

fn opt_bool(input: &JsonValue, field: &str) -> bool {
    input
        .get(field)
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
}

fn db_index(input: &JsonValue) -> Result<u32, DriverError> {
    match input.get("dbIndex").or_else(|| input.get("db_index")) {
        None | Some(JsonValue::Null) => Ok(0),
        Some(index) => index
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                DriverError::InvalidConfig("dbIndex must be a non-negative 32-bit integer".into())
            }),
    }
}

fn opt_string_vec(input: &JsonValue, field: &str) -> Vec<String> {
    input
        .get(field)
        .and_then(JsonValue::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn string_vec(input: &JsonValue, field: &str) -> Result<Vec<String>, DriverError> {
    input
        .get(field)
        .and_then(JsonValue::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_string)
                .collect()
        })
        .ok_or_else(|| {
            DriverError::InvalidConfig(format!("command input requires string array '{field}'"))
        })
}

fn json_ok<T: serde::Serialize>(value: T) -> Result<CommandResult, DriverError> {
    serde_json::to_value(value)
        .map(CommandResult::new)
        .map_err(|e| DriverError::QueryFailed(e.to_string()))
}

fn ok() -> CommandResult {
    CommandResult::new(serde_json::json!({ "ok": true }))
}

pub(super) async fn dispatch(
    driver: &RedisDriver,
    handle: &ConnectionHandle,
    command: &str,
    input: JsonValue,
) -> Result<CommandResult, DriverError> {
    let id = handle.pool_id.as_str();
    let db = db_index(&input)?;

    match command {
        // Native-only; not registered in the generic command catalog.
        "native_zip_pattern_page" => json_ok(driver.zip_pattern_page(handle, input).await?),
        "scan_keys" => {
            let pattern = opt_str(&input, "pattern").unwrap_or("*");
            let cursor = input.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0);
            let count = input
                .get("count")
                .and_then(JsonValue::as_u64)
                .unwrap_or(100) as u32;
            let key_type = opt_str(&input, "keyType").or_else(|| opt_str(&input, "key_type"));
            let with_memory = input
                .get("withMemory")
                .or_else(|| input.get("with_memory"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let no_ttl_only = input
                .get("noTtlOnly")
                .or_else(|| input.get("no_ttl_only"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            // Cumulative COUNT cap for this action; absent/0 means the driver
            // derives it from the DBSIZE it reads anyway (ops_tree_budget).
            let budget = input
                .get("budget")
                .and_then(JsonValue::as_u64)
                .filter(|v| *v > 0);
            let page = driver
                .scan_keys_with_info(
                    handle,
                    db,
                    pattern,
                    cursor,
                    count,
                    key_type,
                    with_memory,
                    no_ttl_only,
                    budget,
                )
                .await?;
            // `dbSize` is the established spelling and must keep working as-is;
            // `dbsize` is additionally appended so all three key-tree commands
            // (scan_keys / list_children / count_matching) carry the same
            // `consumed`/`truncated`/`dbsize` budget trio (PRD §3.2).
            json_ok(serde_json::json!({
                "cursor": page.next_cursor,
                "keys": page.entries,
                "dbSize": page.dbsize,
                "consumed": page.consumed,
                "truncated": page.truncated,
                "dbsize": page.dbsize,
                "exact": page.exact
            }))
        }
        crate::profile::requests::DATABASE_COUNTS => json_ok(driver.db_sizes(handle).await?),
        "list_children" => {
            let prefix = req_str(&input, "prefix")?;
            let cursor = input.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0);
            let count = input
                .get("count")
                .and_then(JsonValue::as_u64)
                .unwrap_or(100) as u32;
            let sep = opt_str(&input, "sep");
            let no_ttl_only = input
                .get("noTtlOnly")
                .or_else(|| input.get("no_ttl_only"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let key_type = opt_str(&input, "keyType").or_else(|| opt_str(&input, "key_type"));
            // `withMemory` adds MEMORY USAGE to the page's TYPE/TTL batch, so it
            // costs no extra round trip; `budget` is the same cumulative COUNT
            // cap as scan_keys (PRD §3.2).
            let with_memory = input
                .get("withMemory")
                .or_else(|| input.get("with_memory"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            let budget = input
                .get("budget")
                .and_then(JsonValue::as_u64)
                .filter(|v| *v > 0);
            let page = driver
                .list_children(
                    handle,
                    db,
                    prefix,
                    cursor,
                    count,
                    sep,
                    no_ttl_only,
                    key_type,
                    with_memory,
                    budget,
                )
                .await?;
            json_ok(serde_json::json!({
                "children": page.entries,
                "cursor": page.next_cursor,
                "consumed": page.consumed,
                "truncated": page.truncated,
                "dbsize": page.dbsize
            }))
        }
        "get_key" => json_ok(
            driver
                .get_key_detail(handle, db, req_str(&input, "key")?)
                .await?,
        ),
        // Read-only attribute probe (PRD §4 I-3): permission / write口径
        // identical to `get_key` (observe category, `redis:allow-info`), and it
        // never reads a value — EXISTS + TYPE + PTTL + MEMORY USAGE only.
        "key_probe" => json_ok(
            driver
                .plugin_key_probe(id, db, req_str(&input, "key")?)
                .await?,
        ),
        "scan_values" => json_ok(driver.scan_values(handle, db, &input).await?),
        "scan_abort" => json_ok(driver.scan_abort(handle, &input).await?),
        "decode_value" => json_ok(crate::decode::decode_value(&input)),
        "get_key_raw" => {
            let with_memory = input
                .get("withMemory")
                .or_else(|| input.get("with_memory"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            json_ok(
                driver
                    .get_key_raw(handle, db, req_str(&input, "key")?, with_memory)
                    .await?,
            )
        }
        "create_key_typed_capability" | "create_key_typed" => {
            // This internal Native route is not part of the generic command catalog.
            let exact_db = input
                .get("dbIndex")
                .and_then(JsonValue::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .filter(|_| input.get("db_index").is_none())
                .ok_or_else(|| {
                    DriverError::InvalidConfig("Typed creation requires exact dbIndex.".into())
                })?;
            if command == "create_key_typed_capability" {
                return json_ok(
                    serde_json::json!({ "supported": driver.typed_create_supported(handle).await? }),
                );
            }
            driver
                .create_key_typed(handle, exact_db, &input)
                .await
                .and_then(json_ok)
        }
        "set_string" => {
            if opt_bool(&input, "createOnly") {
                let edit = crate::ops::guarded_edit::Edit::Create {
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            if input.get("expectedValue").is_some() {
                let edit = crate::ops::guarded_edit::Edit::String {
                    expected: req_str(&input, "expectedValue")?,
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let keep_ttl = crate::ops::write::keep_ttl_policy(&input);
            let outcome = driver
                .plugin_set_string(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "value")?,
                    keep_ttl,
                )
                .await?;
            json_ok(outcome)
        }
        "set_string_raw" => {
            let keep_ttl = crate::ops::write::keep_ttl_policy(&input);
            let b64 = req_str(&input, "dataB64").or_else(|_| req_str(&input, "data_b64"))?;
            let bytes =
                base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64.trim())
                    .map_err(|e| {
                        DriverError::InvalidConfig(format!("invalid base64 payload: {e}"))
                    })?;
            let outcome = driver
                .plugin_set_string_bytes(id, db, req_str(&input, "key")?, &bytes, keep_ttl)
                .await?;
            json_ok(outcome)
        }
        "hash_scan" if opt_bool(&input, "strict") => {
            let (cursor, pattern) = strict_member_scan_input(&input)?;
            json_ok(
                driver
                    .plugin_strict_hash_scan(id, db, req_str(&input, "key")?, cursor, pattern)
                    .await?,
            )
        }
        "hash_scan" => {
            let cursor = input.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0);
            let count = input
                .get("count")
                .and_then(JsonValue::as_u64)
                .unwrap_or(100) as u32;
            let match_pattern =
                opt_str(&input, "matchPattern").or_else(|| opt_str(&input, "match_pattern"));
            let (next, entries) = driver
                .plugin_hash_scan(
                    id,
                    db,
                    req_str(&input, "key")?,
                    cursor,
                    count,
                    match_pattern,
                )
                .await?;
            let fields: Vec<serde_json::Value> = entries
                .into_iter()
                .map(|(f, v)| serde_json::json!({ "field": f, "value": v }))
                .collect();
            json_ok(serde_json::json!({ "cursor": next, "entries": fields }))
        }
        "list_range" => {
            let start = input.get("start").and_then(JsonValue::as_i64).unwrap_or(0);
            let stop = input.get("stop").and_then(JsonValue::as_i64).unwrap_or(-1);
            let items = driver
                .plugin_list_range(id, db, req_str(&input, "key")?, start, stop)
                .await?;
            json_ok(serde_json::json!({ "items": items }))
        }
        "set_scan" | "zset_scan" if opt_bool(&input, "strict") => {
            use crate::ops::member_scan::Kind;

            let kind = if command == "set_scan" {
                Kind::Set
            } else {
                Kind::ZSet
            };
            let (cursor, pattern) = strict_member_scan_input(&input)?;
            json_ok(
                driver
                    .plugin_strict_member_scan(
                        id,
                        db,
                        kind,
                        req_str(&input, "key")?,
                        cursor,
                        pattern,
                    )
                    .await?,
            )
        }
        "set_scan" => {
            let cursor = input.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0);
            let count = input
                .get("count")
                .and_then(JsonValue::as_u64)
                .unwrap_or(100) as u32;
            let match_pattern =
                opt_str(&input, "matchPattern").or_else(|| opt_str(&input, "match_pattern"));
            let (next, members) = driver
                .plugin_set_scan(
                    id,
                    db,
                    req_str(&input, "key")?,
                    cursor,
                    count,
                    match_pattern,
                )
                .await?;
            json_ok(serde_json::json!({ "cursor": next, "members": members }))
        }
        "zset_scan" => {
            let cursor = input.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0);
            let count = input
                .get("count")
                .and_then(JsonValue::as_u64)
                .unwrap_or(100) as u32;
            let match_pattern =
                opt_str(&input, "matchPattern").or_else(|| opt_str(&input, "match_pattern"));
            let (next, members) = driver
                .plugin_zset_scan(
                    id,
                    db,
                    req_str(&input, "key")?,
                    cursor,
                    count,
                    match_pattern,
                )
                .await?;
            let scored: Vec<serde_json::Value> = members
                .into_iter()
                .map(|(m, s)| serde_json::json!({ "member": m, "score": s }))
                .collect();
            json_ok(serde_json::json!({ "cursor": next, "members": scored }))
        }
        "hash_set" => {
            if opt_bool(&input, "createFieldOnly") {
                let edit = crate::ops::guarded_edit::Edit::HashAdd {
                    field: req_str(&input, "field")?,
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            if input.get("expectedValue").is_some() {
                let edit = crate::ops::guarded_edit::Edit::Hash {
                    field: req_str(&input, "field")?,
                    expected: req_str(&input, "expectedValue")?,
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            driver
                .plugin_hash_set(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "field")?,
                    req_str(&input, "value")?,
                )
                .await?;
            Ok(ok())
        }
        "hash_del" => {
            if input.get("expectedValue").is_some() {
                let edit = crate::ops::guarded_edit::Edit::HashRemove {
                    field: req_str(&input, "guardedField")?,
                    previous: req_str(&input, "expectedValue")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let fields = string_vec(&input, "fields")?;
            driver
                .plugin_hash_del(id, db, req_str(&input, "key")?, &fields)
                .await?;
            Ok(ok())
        }
        "list_push" => {
            if opt_bool(&input, "appendExistingOnly") {
                let edit = crate::ops::guarded_edit::Edit::ListAppend {
                    value: req_str(&input, "appendValue")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let side = req_str(&input, "side")?;
            let values = string_vec(&input, "values")?;
            driver
                .plugin_list_push(id, db, req_str(&input, "key")?, side, &values)
                .await?;
            Ok(ok())
        }
        "list_set" => {
            if input.get("expectedValue").is_some() {
                let edit = crate::ops::guarded_edit::Edit::List {
                    index: req_i64(&input, "index")?,
                    expected: req_str(&input, "expectedValue")?,
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            driver
                .plugin_list_set(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_i64(&input, "index")?,
                    req_str(&input, "value")?,
                )
                .await?;
            Ok(ok())
        }
        "list_pop" => {
            if input.get("expectedHead").is_some() {
                let edit = crate::ops::guarded_edit::Edit::ListRemoveHead {
                    previous: req_str(&input, "expectedHead")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            json_ok(
                driver
                    .plugin_list_pop(id, db, req_str(&input, "key")?, req_str(&input, "side")?)
                    .await?,
            )
        }
        "list_index" => json_ok(
            driver
                .plugin_list_index(id, db, req_str(&input, "key")?, req_i64(&input, "index")?)
                .await?,
        ),
        "list_rem" => {
            let count = input.get("count").and_then(JsonValue::as_i64).unwrap_or(1);
            json_ok(
                driver
                    .plugin_list_rem(
                        id,
                        db,
                        req_str(&input, "key")?,
                        count,
                        req_str(&input, "value")?,
                    )
                    .await?,
            )
        }
        "set_add" => {
            if input.get("existingMember").is_some() {
                let edit = crate::ops::guarded_edit::Edit::SetAdd {
                    member: req_str(&input, "existingMember")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let members = string_vec(&input, "members")?;
            driver
                .plugin_set_add(id, db, req_str(&input, "key")?, &members)
                .await?;
            Ok(ok())
        }
        "set_remove" => {
            if input.get("guardedMember").is_some() {
                let edit = crate::ops::guarded_edit::Edit::SetRemove {
                    member: req_str(&input, "guardedMember")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let members = string_vec(&input, "members")?;
            driver
                .plugin_set_remove(id, db, req_str(&input, "key")?, &members)
                .await?;
            Ok(ok())
        }
        "zset_add" => {
            if opt_bool(&input, "createMemberOnly") {
                let edit = crate::ops::guarded_edit::Edit::ZsetAdd {
                    member: req_str(&input, "existingMember")?,
                    score: req_str(&input, "newScore")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            if input.get("expectedScore").is_some() {
                let edit = crate::ops::guarded_edit::Edit::Zset {
                    member: req_str(&input, "existingMember")?,
                    expected: req_str(&input, "expectedScore")?,
                    score: req_str(&input, "newScore")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let members: Vec<ZsetMember> = serde_json::from_value(
                input
                    .get("members")
                    .cloned()
                    .unwrap_or(JsonValue::Array(vec![])),
            )
            .map_err(|e| DriverError::InvalidConfig(e.to_string()))?;
            driver
                .plugin_zset_add(id, db, req_str(&input, "key")?, &members)
                .await?;
            Ok(ok())
        }
        "zset_remove" => {
            if input.get("expectedScore").is_some() {
                let edit = crate::ops::guarded_edit::Edit::ZsetRemove {
                    member: req_str(&input, "guardedMember")?,
                    previous: req_str(&input, "expectedScore")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let members = string_vec(&input, "members")?;
            driver
                .plugin_zset_remove(id, db, req_str(&input, "key")?, &members)
                .await?;
            Ok(ok())
        }
        "delete_keys" => {
            let keys = string_vec(&input, "keys")?;
            json_ok(driver.plugin_delete_keys(id, db, &keys).await?)
        }
        "rename" => {
            if opt_bool(&input, "noOverwrite") {
                let edit = crate::ops::guarded_edit::Edit::Rename {
                    target: req_str(&input, "newKey")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let new_key = input
                .get("newKey")
                .or_else(|| input.get("new_key"))
                .and_then(JsonValue::as_str)
                .ok_or_else(|| {
                    DriverError::InvalidConfig("command input requires 'newKey'".into())
                })?;
            driver
                .plugin_rename_key(id, db, req_str(&input, "key")?, new_key)
                .await?;
            Ok(ok())
        }
        "set_ttl" => {
            if input.get("expectedType").is_some() {
                let edit = crate::ops::guarded_edit::Edit::Ttl {
                    expected_type: req_str(&input, "expectedType")?,
                    seconds: req_i64(&input, "ttlSeconds")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let key = req_str(&input, "key")?;
            let expire_at = input
                .get("expireAt")
                .or_else(|| input.get("expire_at"))
                .and_then(JsonValue::as_i64);
            if let Some(ts) = expire_at {
                driver.plugin_set_expire_at(id, db, key, ts).await?;
            } else {
                let ttl = input
                    .get("ttlSeconds")
                    .or_else(|| input.get("ttl_seconds"))
                    .and_then(JsonValue::as_i64)
                    .ok_or_else(|| {
                        DriverError::InvalidConfig(
                            "command input requires 'ttlSeconds' or 'expireAt'".into(),
                        )
                    })?;
                driver.plugin_set_ttl(id, db, key, ttl).await?;
            }
            Ok(ok())
        }
        "batch_delete_pattern" => json_ok(
            driver
                .plugin_batch_delete_pattern(id, db, req_str(&input, "pattern")?)
                .await?,
        ),
        "batch_set_ttl" => {
            let keys = string_vec(&input, "keys")?;
            let ttl = input
                .get("ttlSeconds")
                .or_else(|| input.get("ttl_seconds"))
                .and_then(JsonValue::as_i64)
                .ok_or_else(|| {
                    DriverError::InvalidConfig("command input requires 'ttlSeconds'".into())
                })?;
            json_ok(driver.plugin_batch_set_ttl(id, db, &keys, ttl).await?)
        }
        "batch_rename_prefix" => {
            let old_prefix = input
                .get("oldPrefix")
                .or_else(|| input.get("old_prefix"))
                .and_then(JsonValue::as_str)
                .ok_or_else(|| {
                    DriverError::InvalidConfig("command input requires 'oldPrefix'".into())
                })?;
            let new_prefix = input
                .get("newPrefix")
                .or_else(|| input.get("new_prefix"))
                .and_then(JsonValue::as_str)
                .ok_or_else(|| {
                    DriverError::InvalidConfig("command input requires 'newPrefix'".into())
                })?;
            let keys = input
                .get("keys")
                .and_then(JsonValue::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(JsonValue::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                });
            json_ok(
                driver
                    .plugin_batch_rename_prefix(id, db, old_prefix, new_prefix, keys)
                    .await?,
            )
        }
        "flush_db" => {
            crate::ops::ensure_flush_allowed(
                req_bool(&input, "allowFlush").or_else(|_| req_bool(&input, "allow_flush"))?,
            )
            .map_err(DriverError::InvalidConfig)?;
            driver.plugin_flush_db(id, db).await?;
            Ok(ok())
        }
        "flush_all" => {
            crate::ops::ensure_flush_allowed(
                req_bool(&input, "allowFlush").or_else(|_| req_bool(&input, "allow_flush"))?,
            )
            .map_err(DriverError::InvalidConfig)?;
            driver.plugin_flush_all(id).await?;
            Ok(ok())
        }
        "count_matching" => {
            // Same cumulative COUNT budget as scan_keys / list_children (PRD
            // §3.2); `truncated` means the count is a floor the UI shows `n+`.
            let budget = input
                .get("budget")
                .and_then(JsonValue::as_u64)
                .filter(|v| *v > 0);
            json_ok(
                driver
                    .plugin_count_matching(id, db, req_str(&input, "pattern")?, budget)
                    .await?,
            )
        }
        "cluster_nodes" => json_ok(driver.plugin_cluster_nodes(id).await?),
        "info" => json_ok(
            driver
                .plugin_info(
                    id,
                    opt_str(&input, "section").map(str::to_string),
                    opt_str(&input, "nodeAddr")
                        .or_else(|| opt_str(&input, "node_addr"))
                        .map(str::to_string),
                )
                .await?,
        ),
        "memory_sample" => json_ok(
            driver
                .plugin_memory_sample(
                    id,
                    db,
                    input
                        .get("limit")
                        .and_then(JsonValue::as_u64)
                        .map(|v| v as u32),
                )
                .await?,
        ),
        "slowlog_get" => json_ok(
            driver
                .plugin_slowlog_get(
                    id,
                    input.get("count").and_then(JsonValue::as_u64).unwrap_or(16) as u32,
                )
                .await?,
        ),
        "slowlog_reset" => {
            crate::ops::observe::ensure_slowlog_reset_confirmed(req_bool(&input, "confirm")?)
                .map_err(DriverError::InvalidConfig)?;
            driver.plugin_slowlog_reset(id).await?;
            Ok(ok())
        }
        "memory_usage_key" => json_ok(
            driver
                .plugin_memory_usage_key(id, req_str(&input, "key")?)
                .await?,
        ),
        "type_distribution" => {
            // Absent / zero => the driver's own default; oversized values are
            // clamped inside the op, never rejected here.
            let sample_limit = input
                .get("sampleLimit")
                .or_else(|| input.get("sample_limit"))
                .and_then(JsonValue::as_u64);
            json_ok(
                driver
                    .plugin_type_distribution(id, db, sample_limit)
                    .await?,
            )
        }
        "key_object_info" => json_ok(
            driver
                .plugin_key_object_info(id, db, req_str(&input, "key")?)
                .await?,
        ),
        "info_filtered" => json_ok(
            driver
                .plugin_info_filtered(
                    id,
                    opt_str(&input, "section").map(str::to_string),
                    opt_str(&input, "search").map(str::to_string),
                    opt_str(&input, "nodeAddr")
                        .or_else(|| opt_str(&input, "node_addr"))
                        .map(str::to_string),
                )
                .await?,
        ),
        "modules_list" => json_ok(driver.plugin_modules_list(id).await?),
        "monitor_start" => {
            let buffer_size = input
                .get("bufferSize")
                .and_then(JsonValue::as_u64)
                .map(|n| n as usize);
            let plan = driver
                .connection_plan(&handle.pool_id)
                .await
                .map_err(|e| DriverError::QueryFailed(e.to_string()))?;
            let monitor_id = crate::ops::monitor::start_monitor(&plan, buffer_size)
                .await
                .map_err(|e| DriverError::QueryFailed(e))?;
            json_ok(serde_json::json!({ "monitorId": monitor_id }))
        }
        "monitor_stop" => {
            let monitor_id = req_str(&input, "monitorId")?;
            crate::ops::monitor::stop_monitor(monitor_id)
                .await
                .map_err(|e| DriverError::QueryFailed(e))?;
            Ok(ok())
        }
        "monitor_get_buffer" => {
            let monitor_id = req_str(&input, "monitorId")?;
            let events = crate::ops::monitor::get_monitor_buffer(monitor_id)
                .await
                .map_err(|e| DriverError::QueryFailed(e))?;
            json_ok(serde_json::json!({ "events": events }))
        }
        "exec" => json_ok(
            driver
                .plugin_exec(
                    id,
                    db,
                    req_str(&input, "commands")?,
                    opt_str(&input, "nodeAddr")
                        .or_else(|| opt_str(&input, "node_addr"))
                        .map(str::to_string),
                )
                .await?,
        ),
        "pubsub_publish" => json_ok(
            driver
                .plugin_pubsub_publish(id, req_str(&input, "channel")?, req_str(&input, "message")?)
                .await?,
        ),
        "pubsub_subscribe" => {
            let channels = opt_string_vec(&input, "channels");
            let patterns = opt_string_vec(&input, "patterns");
            json_ok(
                // The session is addressed by the driver's runtime handle
                // (`pool_id`); the event the subscription produces is attributed
                // to the session's persisted connection config id, which the
                // driver resolves from that handle.
                crate::ops::pubsub::start_subscription(
                    driver,
                    handle.pool_id.clone(),
                    channels,
                    patterns,
                )
                .await
                .map_err(DriverError::QueryFailed)?,
            )
        }
        "pubsub_unsubscribe" => {
            let sub_id = input
                .get("subscriptionId")
                .or_else(|| input.get("subscription_id"))
                .and_then(JsonValue::as_str)
                .ok_or_else(|| {
                    DriverError::InvalidConfig("command input requires 'subscriptionId'".into())
                })?;
            crate::ops::pubsub::unsubscribe(&handle.pool_id, sub_id)
                .await
                .map_err(DriverError::QueryFailed)?;
            Ok(ok())
        }
        "pubsub_list_subscriptions" => {
            let pool_id = &handle.pool_id;
            let subs = crate::ops::pubsub::list_active_subscriptions(pool_id).await;
            json_ok(serde_json::json!({ "subscriptions": subs }))
        }
        "pubsub_stats" => {
            let pool_id = &handle.pool_id;
            let stats = crate::ops::pubsub::pubsub_stats(pool_id).await;
            json_ok(serde_json::json!({
                "totalMessages": stats.total_messages,
                "byChannel": stats.by_channel,
            }))
        }
        "json_get" => json_ok(
            driver
                .plugin_json_get(
                    id,
                    db,
                    req_str(&input, "key")?,
                    opt_str(&input, "path").unwrap_or("$"),
                    opt_bool(&input, "raw"),
                )
                .await?,
        ),
        "json_set" => {
            if input.get("expectedDocument").is_some() {
                let edit = crate::ops::guarded_edit::Edit::Json {
                    expected: req_str(&input, "expectedDocument")?,
                    value: req_str(&input, "value")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            driver
                .plugin_json_set(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "path")?,
                    req_str(&input, "value")?,
                )
                .await?;
            Ok(ok())
        }
        "json_del" => json_ok(
            driver
                .plugin_json_del(id, db, req_str(&input, "key")?, req_str(&input, "path")?)
                .await?,
        ),
        "xrange" => json_ok(
            driver
                .plugin_xrange(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "start")?,
                    req_str(&input, "end")?,
                    input
                        .get("count")
                        .and_then(JsonValue::as_u64)
                        .map(|v| v as u32),
                )
                .await?,
        ),
        "xadd" => {
            if input.get("existingField").is_some() {
                let edit = crate::ops::guarded_edit::Edit::Stream {
                    field: req_str(&input, "existingField")?,
                    value: req_str(&input, "fieldValue")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            let fields: std::collections::HashMap<String, String> =
                serde_json::from_value(input.get("fields").cloned().unwrap_or(JsonValue::Null))
                    .map_err(|e| DriverError::InvalidConfig(e.to_string()))?;
            json_ok(
                driver
                    .plugin_xadd(
                        id,
                        db,
                        req_str(&input, "key")?,
                        &fields,
                        opt_str(&input, "id").map(str::to_string),
                    )
                    .await?,
            )
        }
        "xgroup_create" => {
            if opt_bool(&input, "existingStreamOnly") {
                let edit = crate::ops::guarded_edit::Edit::StreamGroupCreate {
                    group: req_str(&input, "group")?,
                };
                let applied = driver
                    .plugin_guarded_edit(id, db, req_str(&input, "key")?, edit)
                    .await?;
                return json_ok(serde_json::json!({ "applied": applied }));
            }
            driver
                .plugin_xgroup_create(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "group")?,
                    opt_str(&input, "startId")
                        .or_else(|| opt_str(&input, "start_id"))
                        .map(str::to_string),
                )
                .await?;
            Ok(ok())
        }
        "xgroup_destroy" => {
            driver
                .plugin_xgroup_destroy(id, db, req_str(&input, "key")?, req_str(&input, "group")?)
                .await?;
            Ok(ok())
        }
        "xinfo_groups" => json_ok(
            driver
                .plugin_xinfo_groups(id, db, req_str(&input, "key")?)
                .await?,
        ),
        "xinfo_consumers" => json_ok(
            driver
                .plugin_xinfo_consumers(id, db, req_str(&input, "key")?, req_str(&input, "group")?)
                .await?,
        ),
        "stream_lag" => json_ok(
            driver
                .plugin_stream_lag(id, db, req_str(&input, "key")?, req_str(&input, "group")?)
                .await?,
        ),
        "xpending" => json_ok(
            driver
                .plugin_xpending(
                    id,
                    db,
                    req_str(&input, "key")?,
                    req_str(&input, "group")?,
                    opt_str(&input, "start").map(str::to_string),
                    opt_str(&input, "end").map(str::to_string),
                    input
                        .get("count")
                        .and_then(JsonValue::as_u64)
                        .map(|v| v as u32),
                    opt_str(&input, "consumer").map(str::to_string),
                )
                .await?,
        ),
        "xack" => {
            let ids = string_vec(&input, "ids")?;
            json_ok(
                driver
                    .plugin_xack(
                        id,
                        db,
                        req_str(&input, "key")?,
                        req_str(&input, "group")?,
                        &ids,
                    )
                    .await?,
            )
        }
        "stream_overview" => json_ok(
            driver
                .plugin_stream_overview(
                    id,
                    db,
                    input
                        .get("limit")
                        .and_then(JsonValue::as_u64)
                        .map(|v| v as u32),
                )
                .await?,
        ),
        "dump_keys" => {
            let keys = string_vec(&input, "keys")?;
            json_ok(driver.plugin_dump_keys(id, db, &keys).await?)
        }
        "restore_keys" => {
            let entries: Vec<RestoreKeyEntry> =
                serde_json::from_value(input.get("entries").cloned().unwrap_or(JsonValue::Null))
                    .map_err(|e| DriverError::InvalidConfig(e.to_string()))?;
            json_ok(
                driver
                    .plugin_restore_keys(
                        id,
                        db,
                        entries,
                        input
                            .get("replace")
                            .and_then(JsonValue::as_bool)
                            .unwrap_or(false),
                    )
                    .await?,
            )
        }
        other => Err(DriverError::Unsupported(format!(
            "unsupported driver command: {other}"
        ))),
    }
}

#[cfg(test)]
mod strict_member_scan_input_tests {
    use super::strict_member_scan_input;
    use serde_json::json;

    #[test]
    fn keeps_pattern_and_unsigned_cursor_exact() {
        let input = json!({"cursor": u64::MAX, "count":16, "matchPattern": r" a?\[b\] "});
        assert_eq!(
            strict_member_scan_input(&input).unwrap(),
            (u64::MAX, Some(r" a?\[b\] "))
        );
        assert_eq!(
            strict_member_scan_input(&json!({"cursor":0, "matchPattern":""})).unwrap(),
            (0, None)
        );
        assert!(strict_member_scan_input(&json!({"cursor":-1})).is_err());
        assert!(strict_member_scan_input(&json!({"cursor":"1"})).is_err());
        assert!(strict_member_scan_input(&json!({"cursor":0, "count":17})).is_err());
        assert!(
            strict_member_scan_input(&json!({"cursor":0, "matchPattern":"é".repeat(257)})).is_err()
        );
    }
}
