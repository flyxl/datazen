//! Public scan and subscription replies for the key-value workbench.
use crate::ops::{
    member_scan::{BAD_SHAPE, BAD_TEXT, MAX_BYTES, MAX_ROWS, OVER_LIMIT},
    pubsub::EVENT_NAME,
};
use datazen_driver_api::{DriverError, DriverEvent, DriverEventOutlet, DriverEventSink};
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub task_id: String,
    pub cursor: u64,
    pub scanned_keys: u64,
    pub done: bool,
    pub limit_hit: bool,
    pub cancelled: bool,
    pub matched: Vec<SearchHit>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub key: String,
    pub preview: String,
    pub matched_in: SearchField,
}

#[derive(Clone, Copy, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SearchField {
    Key,
    Value,
}

/// Decode a page only after checking its task, cursor and cumulative scan count.
/// The legacy tool also needs the original JSON for display.
pub fn search_page(
    data: &Value,
    include_keys: bool,
    previous: u64,
    task: Option<&str>,
) -> Result<SearchPage, &'static str> {
    use serde::Deserialize;
    const INVALID: &str = "Redis returned an invalid search batch.";
    const MISMATCH: &str = "Redis returned a mismatched search batch.";
    let mut page = SearchPage::deserialize(data).map_err(|_| INVALID)?;
    if page.task_id.is_empty()
        || page.task_id.len() > 128
        || page.matched.len() as u64
            > page
                .scanned_keys
                .saturating_mul(if include_keys { 2 } else { 1 })
        || (page.cancelled && (page.cursor != 0 || page.limit_hit))
        || (!page.cancelled && page.done != (page.cursor == 0))
    {
        return Err(INVALID);
    }
    for hit in &mut page.matched {
        match hit.matched_in {
            SearchField::Value if hit.preview.len() <= 512 => (),
            SearchField::Key if include_keys && hit.preview == hit.key => {
                hit.preview.truncate(hit.preview.floor_char_boundary(512))
            }
            _ => return Err(INVALID),
        }
    }
    let scanned = page.scanned_keys.checked_sub(previous).ok_or(MISMATCH)?;
    if (include_keys && page.matched.len() as u64 > scanned.saturating_mul(2))
        || task.is_some_and(|expected| expected != page.task_id)
    {
        return Err(MISMATCH);
    }
    Ok(page)
}

pub struct Message<'a> {
    pub connection: &'a str,
    pub subscription: &'a str,
    pub timestamp_ms: u64,
    pub channel: &'a str,
    pub payload: &'a str,
}

pub fn install_messages(sink: Arc<dyn DriverEventSink>) {
    let id = crate::RedisPubSubOutlet.outlet_id();
    for outlet in datazen_driver_api::iter_event_outlets() {
        if outlet.outlet_id() == id {
            outlet.install(sink.clone());
        }
    }
}

pub fn message(event: &DriverEvent) -> Option<Message<'_>> {
    if event.name != EVENT_NAME {
        return None;
    }
    let p = &event.payload;
    Some(Message {
        connection: p["connectionId"].as_str()?,
        subscription: p["subscriptionId"].as_str()?,
        timestamp_ms: p["ts"].as_u64()?,
        channel: p["channel"].as_str().unwrap_or_default(),
        payload: p["payload"].as_str().unwrap_or_default(),
    })
}

pub use crate::types::CreateStatus;

pub fn creation(data: &Value) -> CreateStatus {
    data.get("status")
        .filter(|v| v.is_string())
        .and_then(|value| serde::Deserialize::deserialize(value).ok())
        .unwrap_or(CreateStatus::Unknown)
}

pub fn can_create(data: &Value) -> bool {
    data["supported"] == true
}

pub fn applied(data: &Value) -> Option<bool> {
    data["applied"].as_bool()
}

pub fn aborted(data: &Value) -> bool {
    data["aborted"] == true
}

pub fn monitor_id(data: &Value) -> Result<&str, &'static str> {
    data["monitorId"]
        .as_str()
        .ok_or("Redis did not confirm monitor start.")
}

pub fn subscription_ids(data: &Value) -> Result<Vec<String>, &'static str> {
    const INVALID: &str = "Invalid Redis subscription list.";
    data["subscriptions"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|entry| {
            entry["subscriptionId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .ok_or(INVALID)
        })
        .collect()
}

pub fn decode_input(frame: &Value) -> Result<&str, &'static str> {
    if frame["keyType"] != "string" || frame["truncated"] == true {
        return Err("Decode requires a complete Redis String.");
    }
    frame["rawB64"]
        .as_str()
        .filter(|raw| raw.len() <= 5464)
        .ok_or("Native decoding accepts raw values up to 4 KiB.")
}

pub struct Scan {
    budget: &'static str,
    invalid: &'static str,
    bad_text: &'static str,
    failed: &'static str,
}

pub const MEMBERS: Scan = Scan {
    budget: OVER_LIMIT,
    invalid: "Redis returned an invalid member batch.",
    bad_text: BAD_TEXT,
    failed: "Redis member scan failed. Check the connection, key type and read permissions.",
};
pub const HASH: Scan = Scan {
    budget: "Redis Hash batch exceeds the browsing limit. Narrow the pattern and try again.",
    invalid: "Redis returned an invalid Hash batch.",
    bad_text: "Redis Hash browsing requires valid UTF-8 field names and values.",
    failed: "Redis Hash scan failed. Check the connection, key type and read permissions.",
};

type Page<T> = Result<(u64, Vec<T>), &'static str>;

impl Scan {
    /// Only known messages are safe to display. Other errors may contain user data.
    pub fn failure(&self, error: DriverError) -> &'static str {
        let DriverError::QueryFailed(reason) = error else {
            return self.failed;
        };
        match reason.as_str() {
            OVER_LIMIT => self.budget,
            BAD_TEXT => self.bad_text,
            BAD_SHAPE => self.invalid,
            _ => self.failed,
        }
    }

    fn decode<T>(
        &self,
        data: &Value,
        field: &str,
        mut row: impl FnMut(&Value, &mut Budget) -> Result<T, &'static str>,
    ) -> Page<T> {
        let cursor = data["cursor"].as_u64().ok_or(self.invalid)?;
        let items = data[field].as_array().ok_or(self.invalid)?;
        if items.len() > MAX_ROWS {
            return Err(self.budget);
        }
        let mut budget = Budget {
            scan: self,
            remaining: MAX_BYTES,
        };
        let rows = items
            .iter()
            .map(|item| row(item, &mut budget))
            .collect::<Result<_, _>>()?;
        Ok((cursor, rows))
    }
}

struct Budget<'a> {
    scan: &'a Scan,
    remaining: usize,
}

impl Budget<'_> {
    fn retain(&mut self, text: &str) -> Result<String, &'static str> {
        self.remaining = self
            .remaining
            .checked_sub(text.len())
            .ok_or(self.scan.budget)?;
        Ok(text.to_owned())
    }
    fn text(&mut self, value: &Value) -> Result<String, &'static str> {
        self.retain(value.as_str().ok_or(self.scan.invalid)?)
    }
}

/// Ignore invalid rows without dropping valid counts for other databases.
pub fn database_counts(
    data: &Value,
) -> Result<std::collections::BTreeMap<u32, usize>, &'static str> {
    let rows = data.as_array().ok_or("The key counts could not be read.")?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let database = u32::try_from(row["db"].as_u64()?).ok()?;
            let count = usize::try_from(row["keys"].as_u64()?).ok()?;
            Some((database, count))
        })
        .collect())
}

pub fn hash(data: &Value) -> Page<(String, String)> {
    HASH.decode(data, "entries", |v, budget| {
        Ok((budget.text(&v["field"])?, budget.text(&v["value"])?))
    })
}

pub fn set(data: &Value) -> Page<String> {
    MEMBERS.decode(data, "members", |v, budget| budget.text(v))
}

pub fn sorted_set(data: &Value) -> Page<(String, Option<String>)> {
    MEMBERS.decode(data, "members", |v, budget| {
        let member = budget.text(&v["member"])?;
        let score = match v.get("score") {
            Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(budget.retain(&n.to_string())?),
            _ => return Err(MEMBERS.invalid),
        };
        Ok((member, score))
    })
}

/// Only fixed messages may reach the UI. Driver errors may contain keys or values.
pub fn scan_read_error(error: DriverError) -> String {
    match error {
        DriverError::SessionLost =>
            "Redis Sentinel connection was lost. Use Disconnect, reconnect this profile, then reopen this database.".into(),
        _ => "Redis scan_keys failed. Check the connection and read permissions.".into(),
    }
}

/// Protocol names, byte encoding and follow-up reads stay inside the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collection {
    List,
    Set,
    SortedSet,
    Stream,
    Document,
}

impl Collection {
    pub fn request(self, db: u32, key: &str, page_size: usize) -> super::requests::Request {
        use super::requests::*;
        match self {
            Self::List => list_range(db, key, 0, page_size),
            Self::Set => set_preview(db, key),
            Self::SortedSet => sorted_set_preview(db, key),
            Self::Stream => stream_preview(db, key),
            Self::Document => document_preview(db, key),
        }
    }

    pub fn rows(self, data: &Value) -> Option<&[Value]> {
        let name = match self {
            Self::List => "items",
            Self::Set | Self::SortedSet => "members",
            Self::Stream => "entries",
            Self::Document => return None,
        };
        data.get(name)?.as_array().map(Vec::as_slice)
    }
}

/// Only a fully valid lookahead row indicates another page. The extra item
/// belongs to neither the displayed summary nor the editable snapshot.
pub fn list_page(data: &Value, size: usize) -> Option<(&[Value], bool)> {
    let items = Collection::List.rows(data)?;
    if items.len() > size.checked_add(1)? || !items.iter().all(Value::is_string) {
        return None;
    }
    Some((&items[..items.len().min(size)], items.len() > size))
}

pub fn trim_list(data: &mut Value, size: usize) -> bool {
    let more = list_page(data, size).is_some_and(|(_, more)| more);
    if let Some(items) = data.get_mut("items").and_then(Value::as_array_mut) {
        items.truncate(size);
    }
    more
}

pub fn scored_member(row: &Value) -> Option<(&str, &serde_json::Number)> {
    Some((row["member"].as_str()?, row["score"].as_number()?))
}

pub fn stream_entry(
    row: &Value,
    limit: usize,
    display: fn(&str) -> String,
) -> Option<(String, Vec<(String, String)>)> {
    let id = display(row["id"].as_str()?);
    let fields = row["fields"]
        .as_object()?
        .iter()
        .take(limit)
        .map(|(name, value)| Some((display(name), display(value.as_str()?))))
        .collect::<Option<_>>()?;
    Some((id, fields))
}

pub fn document(data: &Value) -> (&Value, Option<&str>) {
    (&data["value"], data["rawText"].as_str())
}

pub enum Preview {
    Missing,
    Truncated,
    String { bytes: Vec<u8>, encoded: String },
    Hash,
    Collection(Collection),
    Unsupported,
}

pub fn preview(data: Value, key: &str) -> Result<(String, i64, Preview), &'static str> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let frame: crate::types::ValueFrame =
        serde_json::from_value(data).map_err(|_| "Redis returned an invalid key detail.")?;
    if frame.key != key {
        return Err("Redis returned detail for a different key.");
    }
    let preview = match frame.key_type.as_str() {
        _ if frame.ttl == -2 => Preview::Missing,
        "string" if frame.truncated => Preview::Truncated,
        "string" => {
            let encoded = frame.raw_b64.ok_or("Redis returned no string bytes.")?;
            let bytes = STANDARD
                .decode(&encoded)
                .map_err(|_| "Redis returned invalid string bytes.")?;
            Preview::String { bytes, encoded }
        }
        "hash" => Preview::Hash,
        "list" => Preview::Collection(Collection::List),
        "set" => Preview::Collection(Collection::Set),
        "zset" => Preview::Collection(Collection::SortedSet),
        "stream" => Preview::Collection(Collection::Stream),
        "ReJSON-RL" => Preview::Collection(Collection::Document),
        _ => Preview::Unsupported,
    };
    Ok((frame.key_type, frame.ttl, preview))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn database_counts_preserve_zero_and_skip_out_of_range_or_malformed_rows() {
        let rows = json!([
            {"db": 2, "keys": 3}, {"db": 2, "keys": 4}, {"db": 6, "keys": 0},
            {"db": 4294967296_u64, "keys": 12}, {"db": -1, "keys": 1},
            {"db": 12, "keys": -1}, {"db": "3", "keys": 2}, null, {}
        ]);
        assert_eq!(database_counts(&rows).unwrap(), [(2, 4), (6, 0)].into());
        assert!(database_counts(&json!([])).unwrap().is_empty());
        assert_eq!(
            database_counts(&json!({})),
            Err("The key counts could not be read.")
        );
    }

    #[test]
    fn database_counts_use_the_registered_read_only_command() {
        use datazen_driver_api::{
            check_command_access, validate_command_input, CommandAccessLevel, DatabaseDriver,
        };
        let (id, input) = crate::profile::requests::database_counts().into_parts();
        assert_eq!(id, "db_sizes");
        assert_eq!(input, json!({}));
        let definition = crate::RedisDriver::new()
            .command_definitions()
            .into_iter()
            .find(|command| command.id == id)
            .unwrap();
        validate_command_input(&definition, &input).unwrap();
        check_command_access(&definition, CommandAccessLevel::Read).unwrap();
    }

    #[test]
    fn unconfirmed_writes_do_not_become_successes_or_conflicts() {
        for status in [
            CreateStatus::Created,
            CreateStatus::AlreadyExists,
            CreateStatus::Conflict,
            CreateStatus::Unsupported,
            CreateStatus::Unknown,
        ] {
            assert_eq!(creation(&json!({"status":status})), status);
        }
        for invalid in [
            json!(null),
            json!({"status":"Created"}),
            json!({"status":true}),
            json!(["created"]),
        ] {
            assert_eq!(creation(&invalid), CreateStatus::Unknown);
            assert_eq!(applied(&invalid), None);
        }
        assert_eq!(applied(&json!({"applied":false})), Some(false));
        assert_eq!(applied(&json!({"applied":true})), Some(true));
        assert_eq!(applied(&json!({"applied":"true"})), None);
        assert!(!can_create(&json!({"supported":1})));
        assert!(!aborted(&json!({"aborted":"true"})));
    }

    #[test]
    fn invalid_subscription_or_partial_value_is_never_consumed() {
        assert_eq!(
            subscription_ids(&json!({"subscriptions":[{"subscriptionId":"a"}]})).unwrap(),
            ["a"]
        );
        assert!(subscription_ids(
            &json!({"subscriptions":[{"subscriptionId":"a"},{"subscriptionId":""}]})
        )
        .is_err());
        assert!(monitor_id(&json!({})).is_err());
        assert!(
            decode_input(&json!({"keyType":"string","rawB64":"AA==","truncated":true})).is_err()
        );
        assert!(decode_input(&json!({"keyType":"string","rawB64":"x".repeat(5465)})).is_err());
        assert_eq!(
            decode_input(&json!({"keyType":"string","rawB64":"AA=="})),
            Ok("AA==")
        );
    }

    #[test]
    fn collection_summaries_exclude_lookahead_and_preserve_full_score_precision() {
        for (extra, more) in [(json!("next"), true), (json!(null), false)] {
            let mut data = json!({"items":["first",extra]});
            assert_eq!(trim_list(&mut data, 1), more);
            assert_eq!(data, json!({"items":["first"]}));
        }
        let member = json!({"member":"id","score":9007199254740993_u64});
        assert_eq!(
            scored_member(&member).unwrap().1.to_string(),
            "9007199254740993"
        );
        assert!(scored_member(&json!({"member":"id","score":"1"})).is_none());
        let doc = json!({"rawText":" { } ","value":{}});
        assert_eq!(document(&doc), (&json!({}), Some(" { } ")));
    }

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
    #[test]
    fn preview_checks_the_key_and_the_bytes_before_display() {
        let mut data =
            json!({"key":"k","keyType":"string","ttl":-1,"truncated":false,"rawB64":"AP8="});
        assert!(
            matches!(preview(data.clone(),"k"), Ok((_, -1, Preview::String{bytes,encoded})) if bytes==[0,255] && encoded=="AP8=")
        );
        assert!(preview(data.clone(), "other").is_err());
        data["rawB64"] = json!("invalid!");
        assert!(preview(data.clone(), "k").is_err());
        data["rawB64"] = Value::Null;
        assert!(preview(data.clone(), "k").is_err());
        data["truncated"] = json!(true);
        assert!(matches!(
            preview(data.clone(), "k"),
            Ok((_, _, Preview::Truncated))
        ));
        data["ttl"] = json!(-2);
        assert!(matches!(preview(data, "k"), Ok((_, _, Preview::Missing))));
    }

    #[test]
    fn preview_handles_only_exact_collection_tokens() {
        let read = |token: &str| {
            preview(
                json!({"key":"k","keyType":token,"ttl":0,"logicalLen":2,"truncated":false}),
                "k",
            )
            .unwrap()
            .2
        };
        for (token, kind) in [
            ("list", Collection::List),
            ("set", Collection::Set),
            ("zset", Collection::SortedSet),
            ("stream", Collection::Stream),
            ("ReJSON-RL", Collection::Document),
        ] {
            assert!(matches!(read(token),Preview::Collection(value) if value==kind));
        }
        assert!(matches!(read("hash"), Preview::Hash));
        assert!(matches!(read("rejson-rl"), Preview::Unsupported));
    }

    #[test]
    fn only_known_scan_errors_reach_the_user() {
        for scan in [HASH, MEMBERS] {
            for (error, expected) in [
                (OVER_LIMIT, scan.budget),
                (BAD_TEXT, scan.bad_text),
                (BAD_SHAPE, scan.invalid),
                ("private detail", scan.failed),
            ] {
                assert_eq!(
                    scan.failure(DriverError::QueryFailed(error.into())),
                    expected
                );
            }
        }
    }

    #[test]
    fn messages_require_a_matching_event_and_both_owners() {
        let mut event = DriverEvent {
            name: EVENT_NAME,
            payload: json!({"connectionId":"profile","subscriptionId":"sub","ts":8}),
        };
        let m = message(&event).unwrap();
        assert_eq!(
            (
                m.connection,
                m.subscription,
                m.timestamp_ms,
                m.channel,
                m.payload
            ),
            ("profile", "sub", 8, "", "")
        );
        event.name = "unrelated";
        assert!(message(&event).is_none());
        event.name = EVENT_NAME;
        for field in ["connectionId", "subscriptionId", "ts"] {
            let saved = event.payload[field].take();
            assert!(message(&event).is_none());
            event.payload[field] = saved;
        }
    }

    #[test]
    fn scans_enforce_row_and_byte_limits_without_truncating() {
        assert_eq!(
            set(&json!({"cursor":0,"members":vec!["";MAX_ROWS+1]})),
            Err(OVER_LIMIT)
        );
        assert_eq!(
            hash(&json!({"cursor":0,"entries":[{"field":"a","value":"b".repeat(MAX_BYTES)}]})),
            Err(HASH.budget)
        );
        assert_eq!(
            sorted_set(&json!({"cursor":0,"members":[{"member":"a"}]})),
            Err(MEMBERS.invalid)
        );
        assert_eq!(
            sorted_set(&json!({"cursor":1,"members":[{"member":"a","score":null}]})),
            Ok((1, vec![("a".into(), None)]))
        );
    }
}

#[cfg(test)]
mod search_tests {
    use super::{search_page, SearchField};
    use serde_json::{json, Value};
    fn valid() -> Value {
        json!({"taskId":"s","cursor":1,"scannedKeys":1,"done":false,"limitHit":false,"cancelled":false,
            "matched":[{"key":"id","matchedIn":"value","preview":"ok"}]})
    }
    #[test]
    fn search_origin_and_preview_are_checked_before_truncation() {
        let mut page = valid();
        let key = "界".repeat(180);
        page["matched"][0] = json!({"key":key,"matchedIn":"key","preview":key});
        assert!(search_page(&page, false, 0, None).is_err());
        let batch = search_page(&page, true, 0, Some("s")).unwrap();
        assert_eq!(batch.matched[0].matched_in, SearchField::Key);
        assert_eq!(batch.matched[0].key, key);
        assert_eq!(batch.matched[0].preview, "界".repeat(170));
        page["matched"][0]["preview"] = json!(format!("{key}x"));
        assert!(search_page(&page, true, 0, None).is_err());
        page["matched"][0]["matchedIn"] = json!("value");
        assert!(search_page(&page, true, 0, None).is_err());
        page["matched"][0]["preview"] = json!("a".repeat(512));
        assert!(search_page(&page, false, 0, None).is_ok());
        page["matched"][0]["matchedIn"] = json!("unknown");
        assert!(search_page(&page, true, 0, None).is_err());
    }
    #[test]
    fn search_rejects_wrong_task_regressing_counts_and_invalid_end_flags() {
        let mut page = valid();
        assert!(search_page(&page, false, 0, Some("other")).is_err());
        assert!(search_page(&page, false, 2, None).is_err());
        assert!(search_page(&page, true, 1, None).is_err());
        assert!(search_page(&page, false, 1, None).is_ok());
        page["done"] = json!(true);
        assert!(search_page(&page, false, 0, None).is_err());
        page["cursor"] = json!(0);
        assert!(search_page(&page, false, 0, None).is_ok());
        page["cancelled"] = json!(true);
        page["limitHit"] = json!(true);
        assert!(search_page(&page, false, 0, None).is_err());
    }
}
