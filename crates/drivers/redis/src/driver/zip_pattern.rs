//! Private Native-only, names-only page for a ZIP pattern preview.
use super::{RedisDriver, RedisLiveConn};
use datazen_driver_api::{ConnectionHandle, DriverError};
use redis::Value;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, time::Duration};

const COUNT_HINT: u32 = 32;
const MAX_RAW_ROWS: usize = 256;
const MAX_RAW_KEY_BYTES: usize = 128 * 1024;
const MAX_UNIQUE: usize = 128;
const MAX_KEY_BYTES: usize = 1024;
const PAGE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    db_index: u32,
    pattern: String,
    cursor: u64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    next_cursor: u64,
    keys: Vec<String>,
    overflow: bool,
}

fn invalid_page() -> DriverError {
    DriverError::QueryFailed("Redis returned unsupported ZIP pattern page data.".into())
}

fn read_failed() -> DriverError {
    DriverError::QueryFailed("Redis ZIP pattern scan failed. Check the connection and read permissions.".into())
}

fn decode(reply: Value) -> Result<Page, DriverError> {
    let Value::Array(parts) = reply else { return Err(invalid_page()); };
    let [Value::BulkString(cursor), Value::Array(rows)] = parts.as_slice() else {
        return Err(invalid_page());
    };
    // No coercion to zero (which means a completed scan).
    if cursor.is_empty() || cursor.len() > 20 || !cursor.iter().all(u8::is_ascii_digit) {
        return Err(invalid_page());
    }
    let next_cursor = std::str::from_utf8(cursor).ok()
        .and_then(|cursor| cursor.parse::<u64>().ok())
        .ok_or_else(invalid_page)?;
    let mut page = Page { next_cursor, keys: Vec::new(), overflow: true };
    // The transport has already received the RESP frame. COUNT is only a
    // server hint, so separately bound retained/decoded raw rows and key bytes.
    if rows.len() > MAX_RAW_ROWS { return Ok(page); }
    let raw_bytes = rows.iter().try_fold(0usize, |total, row| {
        let Value::BulkString(raw) = row else { return Err(invalid_page()); };
        total.checked_add(raw.len()).ok_or_else(invalid_page)
    })?;
    if raw_bytes > MAX_RAW_KEY_BYTES { return Ok(page); }
    let mut seen = HashSet::new();
    for row in rows {
        let Value::BulkString(raw) = row else { return Err(invalid_page()); };
        if raw.is_empty() || raw.len() > MAX_KEY_BYTES {
            return Err(invalid_page());
        }
        let key = std::str::from_utf8(raw).map_err(|_| invalid_page())?;
        if seen.insert(key) {
            if page.keys.len() == MAX_UNIQUE {
                page.keys.clear();
                return Ok(page);
            }
            page.keys.push(key.to_owned());
        }
    }
    page.overflow = false;
    Ok(page)
}

impl RedisDriver {
    pub(crate) async fn zip_pattern_page(
        &self, handle: &ConnectionHandle, wire: serde_json::Value,
    ) -> Result<Page, DriverError> {
        let input: Input = serde_json::from_value(wire)
            .map_err(|_| DriverError::InvalidConfig("Invalid Redis ZIP pattern request.".into()))?;
        if input.pattern.is_empty() || input.pattern.len() > 512 {
            return Err(DriverError::InvalidConfig("Enter a Redis ZIP pattern of 1 to 512 bytes.".into()));
        }
        tokio::time::timeout(PAGE_TIMEOUT, async {
            let mut connections = self.connections.write().await;
            let attached = Self::get_conn(&mut connections, handle).map_err(|_| read_failed())?;
            let RedisLiveConn::Standalone(conn) = &mut attached.live else {
                return Err(DriverError::Unsupported("Redis ZIP pattern scanning requires standalone Redis.".into()));
            };
            // Same exact-DB selection and exclusive connection lock as the
            // normal key browser, without fallback or automatic retry.
            super::select_db_on(conn, input.db_index).await.map_err(|_| read_failed())?;
            let reply = redis::cmd("SCAN")
                .arg(input.cursor).arg("MATCH").arg(&input.pattern).arg("COUNT").arg(COUNT_HINT)
                .query_async::<Value>(conn).await.map_err(|_| read_failed())?;
            decode(reply)
        }).await.map_err(|_| read_failed())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(cursor: &[u8], rows: Vec<Value>) -> Value {
        Value::Array(vec![Value::BulkString(cursor.to_vec()), Value::Array(rows)])
    }
    fn key(bytes: &[u8]) -> Value { Value::BulkString(bytes.to_vec()) }

    #[test]
    fn cursor_utf8_and_exact_keys_are_strict() {
        let page = decode(frame(b"18446744073709551615", vec![key("雪 ".as_bytes()), key("雪 ".as_bytes())])).unwrap();
        assert_eq!(page, Page { next_cursor: u64::MAX, keys: vec!["雪 ".into()], overflow: false });
        assert_eq!(decode(frame(b"17", vec![])).unwrap().next_cursor, 17);
        for cursor in [b"".as_slice(), b"+0", b"18446744073709551616", b"bad"] {
            assert!(decode(frame(cursor, vec![])).is_err());
        }
        assert!(decode(frame(b"0", vec![key(b"\xff")])).is_err());
        assert!(decode(frame(b"0", vec![key(b"")])).is_err());
        assert!(decode(frame(b"0", vec![key(&vec![b'a'; MAX_KEY_BYTES + 1])])).is_err());
        assert!(decode(frame(b"0", vec![Value::Nil])).is_err());
    }

    #[test]
    fn retained_row_and_raw_byte_caps_report_loss_even_at_cursor_zero() {
        let exact = (0..MAX_UNIQUE).map(|i| key(i.to_string().as_bytes())).collect::<Vec<_>>();
        assert_eq!(decode(frame(b"0", exact.clone())).unwrap().keys.len(), MAX_UNIQUE);
        let mut unique_overflow = exact;
        unique_overflow.push(key(b"another"));
        for rows in [
            unique_overflow,
            vec![key(b"duplicate"); MAX_RAW_ROWS + 1],
            vec![key(&vec![b'x'; MAX_KEY_BYTES]); MAX_RAW_KEY_BYTES / MAX_KEY_BYTES + 1],
        ] {
            assert_eq!(decode(frame(b"0", rows)).unwrap(),
                Page { next_cursor: 0, keys: vec![], overflow: true });
        }
    }
}
