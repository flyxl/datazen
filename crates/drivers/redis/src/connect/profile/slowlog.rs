//! Project only bounded presentation fields; never format a raw row or error.
use datazen_driver_api::DriverError;
use serde_json::Value;
use std::net::SocketAddr;

#[derive(Debug)]
pub struct Entry {
    pub id: u64,
    pub timestamp: i64,
    pub duration_us: u64,
    pub command: String,
    pub client_addr: Option<String>,
}

pub const LIMIT: usize = 100;
const INVALID: &str = "Redis returned an invalid slow log.";

const ACL_DENIED: &str = "Redis denied permission to read the slow log.";
const READ_FAILED: &str = "Could not read the Redis slow log.";

pub fn read_error(error: DriverError) -> String {
    // redis 0.27 Display for a RESP extension error is "CODE: detail".
    // Only the fixed prefix on the QueryFailed envelope is examined.
    if super::inspection::denied(&error) {
        ACL_DENIED.into()
    } else {
        READ_FAILED.into()
    }
}

// Unknown, renamed and module commands may contain arbitrary user-supplied text.
// Do not echo them even when they consist entirely of ASCII letters.
fn verb(value: &str) -> String {
    if value.len() <= 32 {
        let upper = value.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "GET"
                | "SET"
                | "MGET"
                | "MSET"
                | "PING"
                | "ECHO"
                | "AUTH"
                | "HELLO"
                | "ACL"
                | "CONFIG"
                | "INFO"
                | "SLOWLOG"
                | "DBSIZE"
                | "SELECT"
                | "DEL"
                | "UNLINK"
                | "EXISTS"
                | "TYPE"
                | "TTL"
                | "PTTL"
                | "EXPIRE"
                | "SCAN"
                | "KEYS"
                | "HGET"
                | "HSET"
                | "HGETALL"
                | "HSCAN"
                | "LRANGE"
                | "LPUSH"
                | "RPUSH"
                | "SADD"
                | "SMEMBERS"
                | "SSCAN"
                | "ZADD"
                | "ZRANGE"
                | "ZSCAN"
                | "XADD"
                | "XRANGE"
                | "XREAD"
                | "MULTI"
                | "EXEC"
                | "EVAL"
                | "EVALSHA"
                | "FCALL"
                | "CLIENT"
                | "MEMORY"
                | "PUBLISH"
                | "SUBSCRIBE"
                | "INCR"
                | "INCRBY"
                | "SETEX"
        ) {
            return upper;
        }
    }
    "Unknown".into()
}

pub fn decode(data: Value) -> Result<Vec<Entry>, String> {
    let rows = data.as_array().ok_or(INVALID)?;
    if rows.len() > LIMIT {
        return Err(INVALID.into());
    }
    rows.iter()
        .map(|row| {
            let command = row["command"]
                .as_array()
                .and_then(|args| args.first())
                .and_then(Value::as_str)
                .ok_or(INVALID)?;
            let client_addr = row["clientAddr"]
                .as_str()
                .filter(|addr| addr.len() <= 64)
                .and_then(|addr| addr.parse::<SocketAddr>().ok())
                .map(|addr| addr.to_string());
            Ok(Entry {
                id: row["id"].as_u64().ok_or(INVALID)?,
                timestamp: row["timestamp"].as_i64().ok_or(INVALID)?,
                duration_us: row["durationUs"].as_u64().ok_or(INVALID)?,
                command: verb(command),
                client_addr,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redis_acl_error_is_distinct_and_never_leaks_detail() {
        assert_eq!(
            read_error(DriverError::QueryFailed(
                "NOPERM: this user has no permissions to run the 'slowlog|get' command".into(),
            )),
            ACL_DENIED
        );
        for error in [
            DriverError::QueryFailed("ERR: key contains NOPERM: secret".into()),
            DriverError::QueryFailed("NOPERMISSION: secret".into()),
            DriverError::ConnectionFailed("NOPERM: secret".into()),
        ] {
            assert_eq!(read_error(error), READ_FAILED);
        }
    }

    #[test]
    fn only_safe_projection_survives() {
        let row = json!({"id":0,"timestamp":10,"durationUs":12,"command":["auth","my-password"],
            "clientAddr":"[::1]:123","clientName":"my-secret-name"});
        let mut other = row.clone();
        other["command"] = json!(["my-secret-verb"]);
        other["clientAddr"] = json!("secret@127.0.0.1:12");
        let rows = decode(json!([row, other])).unwrap();
        assert_eq!(
            (rows[0].command.as_str(), rows[0].client_addr.as_deref()),
            ("AUTH", Some("[::1]:123"))
        );
        assert_eq!(
            (rows[1].command.as_str(), rows[1].client_addr.as_deref()),
            ("Unknown", None)
        );
        assert!(!format!("{rows:?}").contains("my-"));
    }

    #[test]
    fn empty_is_distinct_from_invalid_or_oversized() {
        assert!(decode(json!([])).unwrap().is_empty());
        let row = json!({"id":1,"timestamp":2,"durationUs":3,"command":["get"]});
        assert_eq!(
            decode(Value::Array(vec![row.clone(); LIMIT]))
                .unwrap()
                .len(),
            LIMIT
        );
        assert!(decode(Value::Array(vec![row; LIMIT + 1])).is_err());
        assert!(decode(json!([{"command":["password"]}])).is_err());
    }
}
