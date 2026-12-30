//! Typed key-value operations. Command identifiers, guarded writes and JSON field names
//! belong to the provider. The caller supplies the current session and owns its deadlines.
use datazen_driver_api::{CommandResult, ConnectionHandle, DatabaseDriver, DriverError};
use serde_json::{json, Value};

pub struct Request {
    command: &'static str,
    args: Value,
}

impl Request {
    fn new(command: &'static str, args: Value) -> Self {
        Self { command, args }
    }

    /// Interoperability with command recorders and the driver's command port.
    pub fn into_parts(self) -> (&'static str, Value) {
        (self.command, self.args)
    }

    pub async fn execute(
        self,
        driver: &dyn DatabaseDriver,
        handle: &ConnectionHandle,
    ) -> Result<CommandResult, DriverError> {
        driver
            .execute_command(handle, self.command, self.args)
            .await
    }
}

/// A redacted failure for callers without operation-specific error handling.
pub async fn call(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    request: Request,
) -> Result<Value, String> {
    let command = request.command;
    request
        .execute(driver, handle)
        .await
        .map(|output| output.data)
        .map_err(|_| format!("Redis {command} failed. Check the connection and read permissions."))
}

/// An atomic edit is successful only with explicit confirmation. A
/// negative acknowledgement indicates a conflict, not a transport error.
pub async fn confirm_edit(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    request: Request,
) -> Result<bool, &'static str> {
    let result = request.execute(driver, handle).await.map_err(|_| {
        "Redis did not confirm the edit. Check the connection, write permissions, and EVAL support; refresh before retrying."
    })?;
    super::replies::applied(&result.data)
        .ok_or("Redis did not confirm the edit. Refresh before retrying.")
}

pub const DATABASE_COUNTS: &str = "db_sizes";

pub fn database_counts() -> Request {
    Request::new(DATABASE_COUNTS, json!({}))
}

// Key discovery and single-key operations.
pub fn abort_scan(task: &str) -> Request {
    Request::new("scan_abort", json!({"taskId": task}))
}

pub fn monitor_stop(id: &str) -> Request {
    Request::new("monitor_stop", json!({"monitorId": id}))
}

pub fn scan_keys(
    db: u32,
    cursor: u64,
    pattern: &str,
    key_type: Option<&str>,
    persistent: bool,
) -> Request {
    Request::new(
        "scan_keys",
        json!({
            "dbIndex": db,
            "cursor": cursor,
            "pattern": pattern,
            "count": 32,
            "budget": 32,
            "keyType": key_type,
            "noTtlOnly": persistent
        }),
    )
}

pub fn archive_page(db: u32, pattern: &str, cursor: u64) -> Request {
    Request::new(
        "native_zip_pattern_page",
        json!({"dbIndex": db, "pattern": pattern, "cursor": cursor}),
    )
}

pub fn folder(db: u32, prefix: &str, cursor: u64, key_type: Option<&str>) -> Request {
    Request::new(
        "list_children",
        json!({
            "dbIndex": db,
            "prefix": prefix,
            "cursor": cursor,
            "keyType": key_type,
            "count": 32,
            "budget": 128,
            "sep": ":"
        }),
    )
}

pub fn slow_log(count: usize) -> Request {
    Request::new("slowlog_get", json!({"count": count}))
}

pub fn stream_groups(db: u32, key: &str) -> Request {
    Request::new("xinfo_groups", json!({"dbIndex": db, "key": key}))
}

pub fn create_key(db: u32, key: &str, initial: &impl serde::Serialize) -> Request {
    Request::new(
        "create_key_typed",
        json!({"dbIndex": db, "key": key, "initial": initial}),
    )
}

pub fn can_create_key(db: u32) -> Request {
    Request::new("create_key_typed_capability", json!({"dbIndex": db}))
}

pub fn key_detail(db: u32, key: &str) -> Request {
    Request::new("get_key_raw", json!({"dbIndex": db, "key": key}))
}

pub fn replace_string(db: u32, key: &str, expected: &str, value: &str) -> Request {
    Request::new(
        "set_string",
        json!({"dbIndex": db, "key": key, "expectedValue": expected, "value": value}),
    )
}

pub fn replace_hash_field(db: u32, key: &str, field: &str, expected: &str, value: &str) -> Request {
    Request::new(
        "hash_set",
        json!({
            "dbIndex": db,
            "key": key,
            "field": field,
            "expectedValue": expected,
            "value": value
        }),
    )
}

pub fn replace_ttl(db: u32, key: &str, expected_type: &str, seconds: i64) -> Request {
    Request::new(
        "set_ttl",
        json!({
            "dbIndex": db,
            "key": key,
            "expectedType": expected_type,
            "ttlSeconds": seconds
        }),
    )
}

// Archive and guarded collection operations.
pub fn dump_keys(db: u32, keys: &[String]) -> Request {
    Request::new("dump_keys", json!({"dbIndex": db, "keys": keys}))
}

pub fn restore_keys(db: u32, entries: &[Value]) -> Request {
    Request::new(
        "restore_keys",
        json!({"dbIndex": db, "entries": entries, "replace": false}),
    )
}

pub fn create_hash_field(db: u32, key: &str, field: &str, value: &str) -> Request {
    Request::new(
        "hash_set",
        json!({
            "dbIndex": db,
            "key": key,
            "createFieldOnly": true,
            "field": field,
            "value": value
        }),
    )
}

pub fn set_preview(db: u32, key: &str) -> Request {
    Request::new(
        "set_scan",
        json!({"dbIndex": db, "key": key, "cursor": 0, "count": 16}),
    )
}

pub fn sorted_set_preview(db: u32, key: &str) -> Request {
    Request::new(
        "zset_scan",
        json!({"dbIndex": db, "key": key, "cursor": 0, "count": 16}),
    )
}

pub fn list_range(db: u32, key: &str, offset: usize, stop: usize) -> Request {
    Request::new(
        "list_range",
        json!({"dbIndex": db, "key": key, "start": offset, "stop": stop}),
    )
}

pub fn stream_preview(db: u32, key: &str) -> Request {
    Request::new(
        "xrange",
        json!({"dbIndex": db, "key": key, "start":"-", "end":"+", "count": 16}),
    )
}

pub fn document_preview(db: u32, key: &str) -> Request {
    Request::new(
        "json_get",
        json!({"dbIndex": db, "key": key, "path":"$", "raw": true}),
    )
}

pub fn replace_list_item(db: u32, key: &str, index: usize, expected: &str, value: &str) -> Request {
    Request::new(
        "list_set",
        json!({
            "dbIndex": db,
            "key": key,
            "index": index,
            "expectedValue": expected,
            "value": value
        }),
    )
}

pub fn remove_hash_field(db: u32, key: &str, field: &str, previous: &str) -> Request {
    Request::new(
        "hash_del",
        json!({
            "dbIndex": db,
            "key": key,
            "fields": [field],
            "guardedField": field,
            "expectedValue": previous
        }),
    )
}

pub fn remove_list_head(db: u32, key: &str, previous: &str) -> Request {
    Request::new(
        "list_pop",
        json!({"dbIndex": db, "key": key, "side":"left", "expectedHead": previous}),
    )
}

pub fn remove_member(db: u32, key: &str, member: &str) -> Request {
    Request::new(
        "set_remove",
        json!({"dbIndex": db, "key": key, "members": [member], "guardedMember": member}),
    )
}

pub fn remove_scored_member(db: u32, key: &str, member: &str, score: &str) -> Request {
    Request::new(
        "zset_remove",
        json!({
            "dbIndex": db,
            "key": key,
            "members": [member],
            "guardedMember": member,
            "expectedScore": score
        }),
    )
}

pub fn append_list(db: u32, key: &str, value: &str) -> Request {
    Request::new(
        "list_push",
        json!({
            "dbIndex": db,
            "key": key,
            "appendExistingOnly": true,
            "appendValue": value,
            "side":"right",
            "values": [value]
        }),
    )
}

pub fn add_scored_member(db: u32, key: &str, member: &str, score: f64) -> Request {
    Request::new(
        "zset_add",
        json!({
            "dbIndex": db,
            "key": key,
            "createMemberOnly": true,
            "existingMember": member,
            "newScore": score.to_string(),
            "members": [{"member": member,
            "score": score}]
        }),
    )
}

pub fn replace_score(db: u32, key: &str, member: &str, score: f64, expected: &str) -> Request {
    Request::new(
        "zset_add",
        json!({
            "dbIndex": db,
            "key": key,
            "members": [{"member": member,
            "score": score}],
            "expectedScore": expected,
            "existingMember": member,
            "newScore": score.to_string()
        }),
    )
}

pub fn add_member(db: u32, key: &str, value: &str) -> Request {
    Request::new(
        "set_add",
        json!({"dbIndex": db, "key": key, "members": [value], "existingMember": value}),
    )
}

pub fn append_stream_entry(db: u32, key: &str, field: &str, value: &str) -> Request {
    Request::new(
        "xadd",
        json!({
            "dbIndex": db,
            "key": key,
            "fields": {(field): value},
            "existingField": field,
            "fieldValue": value
        }),
    )
}

pub fn replace_document(db: u32, key: &str, expected: &str, value: &str) -> Request {
    Request::new(
        "json_set",
        json!({
            "dbIndex": db,
            "key": key,
            "path":"$",
            "expectedDocument": expected,
            "value": value
        }),
    )
}

// Inspection, streams, subscriptions, and console commands.
pub fn info() -> Request {
    Request::new("info", json!({}))
}

pub fn memory_sample(db: u32, limit: usize) -> Request {
    Request::new("memory_sample", json!({"dbIndex": db, "limit": limit}))
}

pub fn subscriptions() -> Request {
    Request::new("pubsub_list_subscriptions", json!({}))
}

pub fn unsubscribe(id: &str) -> Request {
    Request::new("pubsub_unsubscribe", json!({"subscriptionId": id}))
}

pub fn subscribe(channels: &[String], patterns: &[String]) -> Request {
    Request::new(
        "pubsub_subscribe",
        json!({"channels": &channels, "patterns": &patterns}),
    )
}

pub fn create_string(db: u32, key: &str, value: &str) -> Request {
    Request::new(
        "set_string",
        json!({"dbIndex": db, "key": key, "value": value, "createOnly": true}),
    )
}

pub(super) fn console(db: u32, commands: &str) -> Request {
    Request::new("exec", json!({"dbIndex": db, "commands": commands}))
}

pub fn cluster_nodes() -> Request {
    Request::new("cluster_nodes", json!({}))
}

pub fn key_properties(db: u32, key: &str) -> Request {
    Request::new("key_object_info", json!({"dbIndex": db, "key": key}))
}

pub fn decode(codec: &str, raw: &str) -> Request {
    Request::new("decode_value", json!({"codec": codec, "data": raw}))
}

pub fn stream_consumers(db: u32, key: &str, group: &str) -> Request {
    Request::new(
        "xinfo_consumers",
        json!({"dbIndex": db, "key": key, "group": group}),
    )
}

pub fn stream_pending(db: u32, key: &str, group: &str) -> Request {
    Request::new(
        "xpending",
        json!({"dbIndex": db, "key": key, "group": group, "count": 32}),
    )
}

pub fn create_stream_group(db: u32, key: &str, group: &str) -> Request {
    Request::new(
        "xgroup_create",
        json!({"dbIndex": db, "key": key, "group": group, "existingStreamOnly": true}),
    )
}

pub fn ack_stream_entry(db: u32, key: &str, group: &str, entry: &str) -> Request {
    Request::new(
        "xack",
        json!({"dbIndex": db, "key": key, "group": group, "ids": [entry]}),
    )
}

pub fn monitor_start(capacity: usize) -> Request {
    Request::new("monitor_start", json!({"bufferSize": capacity}))
}

pub fn monitor_buffer(id: &str) -> Request {
    Request::new("monitor_get_buffer", json!({"monitorId": id}))
}

pub fn rename_key(db: u32, key: &str, new_key: &str) -> Request {
    Request::new(
        "rename",
        json!({"dbIndex": db, "key": key, "newKey": new_key, "noOverwrite": true}),
    )
}

pub fn delete_key(db: u32, key: &str) -> Request {
    Request::new("delete_keys", json!({"dbIndex": db, "keys": [key]}))
}

pub fn publish(channel: &str, message: &str) -> Request {
    Request::new(
        "pubsub_publish",
        json!({"channel": channel, "message": message}),
    )
}

#[derive(Clone, Copy)]
pub struct ScanBudget {
    pub max_keys: u64,
    pub bytes: u64,
    pub peek: u64,
    pub count: u64,
}

pub fn scan_values(
    db: u32,
    query: &str,
    pattern: &str,
    all: bool,
    task: Option<&str>,
    cursor: u64,
    budget: ScanBudget,
) -> Request {
    Request::new(
        "scan_values",
        json!({
            "dbIndex": db, "query": query, "pattern": pattern, "mode": if all {"all"} else {"value"},
            "taskId": task, "cursor": cursor, "maxKeys": budget.max_keys, "byteBudget": budget.bytes,
            "perValuePeek": budget.peek, "count": budget.count,
        }),
    )
}

fn scan_members(
    command: &'static str,
    db: u32,
    key: &str,
    cursor: u64,
    pattern: &str,
) -> Result<Request, &'static str> {
    if pattern.len() > 512 {
        return Err(if command == "hash_scan" {
            "Redis Hash filter is too long."
        } else {
            "Redis member filter is too long."
        });
    }
    let mut args =
        json!({"strict": true, "dbIndex": db, "key": key, "cursor": cursor, "count": 16});
    if !pattern.is_empty() {
        args["matchPattern"] = json!(pattern);
    }
    Ok(Request::new(command, args))
}

pub fn scan_hash(db: u32, key: &str, cursor: u64, pattern: &str) -> Result<Request, &'static str> {
    scan_members("hash_scan", db, key, cursor, pattern)
}

pub fn scan_set(db: u32, key: &str, cursor: u64, pattern: &str) -> Result<Request, &'static str> {
    scan_members("set_scan", db, key, cursor, pattern)
}

pub fn scan_sorted_set(
    db: u32,
    key: &str,
    cursor: u64,
    pattern: &str,
) -> Result<Request, &'static str> {
    scan_members("zset_scan", db, key, cursor, pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_keeps_exact_separator_and_optional_filter() {
        assert_eq!(
            folder(3, "docs:", u64::MAX, None).into_parts(),
            (
                "list_children",
                json!({
                    "dbIndex":3, "prefix":"docs:", "cursor":u64::MAX,
                    "keyType":null, "count":32, "budget":128, "sep":":"
                })
            )
        );
        assert_eq!(
            scan_keys(3, 4, "a*", Some("string"), true).into_parts(),
            (
                "scan_keys",
                json!({
                    "dbIndex":3,"cursor":4,"pattern":"a*","count":32,
                    "budget":32,"keyType":"string","noTtlOnly":true
                })
            )
        );
    }

    #[test]
    fn search_keeps_budget_mode_and_restart_identity() {
        let budget = ScanBudget {
            max_keys: 99,
            bytes: 63,
            peek: 12,
            count: 3,
        };
        let first = scan_values(2, "v", "a*", false, None, 0, budget).into_parts();
        assert_eq!(
            first,
            (
                "scan_values",
                json!({
                    "dbIndex":2,"query":"v","pattern":"a*","mode":"value","taskId":null,
                    "cursor":0,"maxKeys":99,"byteBudget":63,"perValuePeek":12,"count":3
                })
            )
        );
        let next = scan_values(2, "v", "*", true, Some("search"), u64::MAX, budget)
            .into_parts()
            .1;
        assert_eq!(next["mode"], "all");
        assert_eq!(next["taskId"], "search");
        assert_eq!(next["cursor"], u64::MAX);
        assert_eq!(
            abort_scan("search").into_parts(),
            ("scan_abort", json!({"taskId":"search"}))
        );
    }

    #[test]
    fn mutation_guards_are_operation_specific() {
        let create = create_string(0, "item", "v").into_parts().1;
        assert_eq!(create["createOnly"], true);
        assert!(create.get("expectedValue").is_none());
        let replace = replace_string(0, "item", "old", "v").into_parts().1;
        assert_eq!(replace["expectedValue"], "old");
        assert!(replace.get("createOnly").is_none());
        assert_eq!(rename_key(0, "a", "b").into_parts().1["noOverwrite"], true);
        assert_eq!(restore_keys(0, &[]).into_parts().1["replace"], false);
        let remove = remove_scored_member(1, "k", "entry", "1.5").into_parts().1;
        assert_eq!(remove["guardedMember"], "entry");
        assert_eq!(remove["expectedScore"], "1.5");
        let score = replace_score(1, "k", "entry", 3.5, "1.5").into_parts().1;
        assert_eq!(score["newScore"], "3.5");
        assert_eq!(score["members"][0]["score"], 3.5);
    }

    #[test]
    fn member_scans_enforce_the_same_byte_limit() {
        for (scan, command) in [
            (
                scan_set as fn(u32, &str, u64, &str) -> Result<Request, &'static str>,
                "set_scan",
            ),
            (scan_sorted_set, "zset_scan"),
            (scan_hash, "hash_scan"),
        ] {
            let (name, value) = scan(1, "k", u64::MAX, "").unwrap().into_parts();
            assert_eq!(name, command);
            assert_eq!(value["strict"], true);
            assert_eq!(value["cursor"], u64::MAX);
            assert!(value.get("matchPattern").is_none());
            assert!(scan(1, "k", 0, &"界".repeat(171)).is_err());
        }
    }
}
