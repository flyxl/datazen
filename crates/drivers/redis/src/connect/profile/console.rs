//! Approved read-only console operations for the key-value workbench.
use super::requests::{self, Request};
use serde_json::Value;

/// Verb and whether the client may suggest a loaded key as the first argument.
/// Keep display order stable. Authorisation is checked again for every dispatch.
pub const COMMANDS: &[(&str, bool)] = &[
    ("DBSIZE", false),
    ("EXISTS", true),
    ("GET", true),
    ("HEXISTS", false),
    ("HGET", true),
    ("HLEN", true),
    ("INFO", false),
    ("LINDEX", true),
    ("LLEN", true),
    ("PING", false),
    ("PTTL", true),
    ("SCARD", true),
    ("SISMEMBER", true),
    ("STRLEN", true),
    ("TIME", false),
    ("TTL", true),
    ("TYPE", true),
    ("XLEN", true),
    ("ZCARD", true),
    ("ZSCORE", true),
];

const MAX_BATCH: usize = 8;
const INVALID_REPLY: &str = "Redis returned an invalid Console response.";

fn read_console(command: &str) -> Result<&str, ()> {
    let command = command.trim();
    let verb = command.split_ascii_whitespace().next().ok_or(())?;
    (command.len() <= 4096
        && !command.chars().any(char::is_control)
        && COMMANDS
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(verb)))
    .then_some(command)
    .ok_or(())
}

fn console_batch(commands: &[String]) -> Result<String, ()> {
    if !(1..=MAX_BATCH).contains(&commands.len()) {
        return Err(());
    }
    let mut batch = String::new();
    for command in commands {
        if !batch.is_empty() {
            batch.push('\n');
        }
        batch.push_str(read_console(command)?);
        if batch.len() > 8192 {
            return Err(());
        }
    }
    Ok(batch)
}

/// Build a single request only after validating the entire queue.
pub fn request(db: u32, commands: &[String]) -> Option<Request> {
    Some(requests::console(db, &console_batch(commands).ok()?))
}

/// Deliver only success values and failure markers, never echoed commands or server errors.
pub fn results(data: &Value, expected: usize) -> Result<Vec<Option<&str>>, &'static str> {
    let rows = data["results"]
        .as_array()
        .filter(|rows| (1..=MAX_BATCH).contains(&expected) && rows.len() == expected)
        .ok_or(INVALID_REPLY)?;
    rows.iter()
        .map(|row| match row["ok"].as_bool() {
            Some(true) => row["value"].as_str().map(Some).ok_or(INVALID_REPLY),
            Some(false) => Ok(None),
            None => Err(INVALID_REPLY),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_catalog_and_wire_request_agree() {
        assert_eq!(COMMANDS.len(), 20);
        assert_eq!(COMMANDS.iter().filter(|c| c.1).count(), 15);
        for (verb, _) in COMMANDS {
            let lower = verb.to_ascii_lowercase();
            let (name, args) = request(3, &[format!(" {lower} ")]).unwrap().into_parts();
            assert_eq!(name, "exec");
            assert_eq!(args, serde_json::json!({"dbIndex":3,"commands":lower}));
        }
        assert!(request(3, &["PING".into(), "UNLINK test".into()]).is_none());
        assert!(request(3, &[format!("GET {}", "a".repeat(4093))]).is_none());
        let first = format!("GET {}", "a".repeat(4092));
        assert!(request(3, &[first.clone(), first[..4095].into()]).is_some());
        assert!(request(3, &[first.clone(), first]).is_none());
    }

    #[test]
    fn console_batches_are_validated_before_dispatch() {
        assert_eq!(
            console_batch(&["PING".into(), "GET k".into()]).unwrap(),
            "PING\nGET k"
        );
        assert!(console_batch(&["PING".into(), "SET k value".into()]).is_err());
        assert!(console_batch(&[]).is_err());
        assert!(console_batch(&vec!["PING".into(); 9]).is_err());
    }

    #[test]
    fn console_fails_closed_for_unknown_commands_and_multiple_lines() {
        assert!(read_console("GET test").is_ok());
        for text in [
            "EVAL x",
            "UNLINK test",
            "FLUSHALL",
            "GET key\nSET key value",
            "",
        ] {
            assert!(read_console(text).is_err(), "{text}");
        }
    }
}
