//! Native Redis overview. INFO is the only mandatory server round trip.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Duration;

use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{KvOverview, KvOverviewMemory};
use serde_json::{json, Value};

use super::call;

const METRICS: &[(&str, &[(&str, &str)])] = &[
    (
        "Server",
        &[
            ("Redis version", "redis_version"),
            ("Mode", "redis_mode"),
            ("Role", "role"),
            ("Uptime (s)", "uptime_in_seconds"),
            ("Connected clients", "connected_clients"),
            ("Blocked clients", "blocked_clients"),
        ],
    ),
    (
        "Performance",
        &[
            ("Ops/s", "instantaneous_ops_per_sec"),
            ("Total commands", "total_commands_processed"),
            ("Used memory", "used_memory_human"),
            ("Max memory", "maxmemory_human"),
            ("Fragmentation ratio", "mem_fragmentation_ratio"),
            ("Evicted keys", "evicted_keys"),
            ("Expired keys", "expired_keys"),
        ],
    ),
];

fn info_fields(info: &str) -> BTreeMap<&str, &str> {
    info.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(':'))
        .collect()
}

fn memory(fields: &BTreeMap<&str, &str>) -> KvOverviewMemory {
    let bytes = |key| fields.get(key).and_then(|value| value.trim().parse::<u64>().ok());
    KvOverviewMemory { used_bytes: bytes("used_memory"), max_bytes: bytes("maxmemory") }
}

fn info_summary(fields: &BTreeMap<&str, &str>) -> String {
    let mut summary = String::new();
    for (section, metrics) in METRICS {
        let _ = writeln!(summary, "{section}");
        for (label, key) in *metrics {
            if let Some(value) = fields.get(key) {
                let _ = writeln!(summary, "{label}: {value}");
            }
        }
        summary.push('\n');
    }
    let _ = writeln!(summary, "Keyspace");
    let mut databases: Vec<_> = fields
        .iter()
        .filter_map(|(db, value)| Some((db.strip_prefix("db")?.parse::<u32>().ok()?, value)))
        .collect();
    databases.sort_unstable_by_key(|(db, _)| *db);
    if databases.is_empty() {
        let _ = writeln!(summary, "No populated databases reported.");
    } else {
        for (db, value) in databases.into_iter().take(32) {
            let _ = writeln!(summary, "DB {db}: {value}");
        }
    }
    summary
}

pub(super) async fn overview(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    cluster: bool,
) -> Result<KvOverview, String> {
    let info = call(driver, handle, "info", json!({}));
    let info = if cluster {
        tokio::time::timeout(Duration::from_secs(5), info)
            .await
            .map_err(|_| "Redis Cluster overview timed out. Check cluster availability and retry.")??
    } else {
        info.await?
    };
    let raw = info
        .as_str()
        .ok_or("Redis returned an invalid INFO response.")?;
    let fields = info_fields(raw);
    let memory = memory(&fields);
    let mut summary = info_summary(&fields);
    summary.push_str("\nRecent slow commands\n");
    let slowlog = call(driver, handle, "slowlog_get", json!({"count":3}));
    let slowlog = if cluster {
        match tokio::time::timeout(Duration::from_secs(2), slowlog).await {
            Ok(result) => result,
            Err(_) => {
                summary.push_str("Unavailable: Redis Cluster slow log timed out.\n");
                return Ok(KvOverview { summary, memory });
            }
        }
    } else {
        slowlog.await
    };
    match slowlog {
        Ok(rows) if rows.as_array().is_some_and(Vec::is_empty) => summary.push_str("No entries.\n"),
        Ok(rows) => {
            for row in rows.as_array().into_iter().flatten().take(3) {
                // Display the verb only: arguments may contain application data.
                let verb = row["command"]
                    .get(0)
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown");
                let verb: String = verb.chars().filter(|c| !c.is_control()).take(32).collect();
                let latency = row["durationUs"].as_u64().unwrap_or(0);
                let _ = writeln!(summary, "{verb}: {latency} µs");
            }
        }
        Err(_) => summary.push_str("Unavailable with this connection's permissions.\n"),
    }
    Ok(KvOverview { summary, memory })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_summary_formats_sparse_keyspace_in_numeric_order() {
        let data = "# Server\r\nredis_version:8.0\r\n# Keyspace\r\ndb10:keys=1\r\ndb2:keys=3\r\n";
        let summary = info_summary(&info_fields(data));
        assert!(summary.contains("Redis version: 8.0"));
        assert!(summary.find("DB 2:").unwrap() < summary.find("DB 10:").unwrap());
        assert!(!summary.contains("Connected clients:"));
    }
    #[test]
    fn memory_uses_exact_fields_and_does_not_treat_missing_as_unlimited() {
        assert_eq!(memory(&info_fields("used_memory:3080142\r\nmaxmemory:9999991\r\nused_memory_human:2.94M")),
            KvOverviewMemory { used_bytes: Some(3080142), max_bytes: Some(9999991) });
        assert_eq!(memory(&info_fields("maxmemory:0")).max_bytes, Some(0));
        assert_eq!(memory(&info_fields("used_memory_human:1M\nmaxmemory:-1")), KvOverviewMemory::default());
        assert_eq!(memory(&info_fields("maxmemory:18446744073709551616")).max_bytes, None);
    }
}
