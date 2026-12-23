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
            ("Architecture", "arch_bits"),
            ("Uptime", "uptime_in_days"),
            ("Connected clients", "connected_clients"),
            ("Blocked clients", "blocked_clients"),
        ],
    ),
    (
        "Performance",
        &[
            ("Ops / sec", "instantaneous_ops_per_sec"),
            ("Commands processed", "total_commands_processed"),
            ("used_memory", "used_memory_human"),
            ("maxmemory", "maxmemory_human"),
            ("Fragmentation ratio", "mem_fragmentation_ratio"),
            ("Eviction policy", "maxmemory_policy"),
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
    let bytes = |key| {
        fields
            .get(key)
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    KvOverviewMemory {
        used_bytes: bytes("used_memory"),
        max_bytes: bytes("maxmemory"),
    }
}

fn info_summary(fields: &BTreeMap<&str, &str>) -> String {
    let mut summary = String::new();
    for (section, metrics) in METRICS {
        let _ = writeln!(summary, "{section}");
        for (label, key) in *metrics {
            if *key == "maxmemory_human" {
                let unlimited = fields
                    .get("maxmemory")
                    .and_then(|value| value.trim().parse::<i64>().ok())
                    .is_none_or(|value| value <= 0);
                if unlimited {
                    let _ = writeln!(summary, "maxmemory (no limit): unlimited");
                    continue;
                }
            }
            if *key == "mem_fragmentation_ratio" && !fields.contains_key(key) {
                if let Some(value) = fields
                    .get("mem_fragmentation_ratio_old")
                    .or_else(|| fields.get("mem_fragmentation_ratio_new"))
                {
                    let _ = writeln!(summary, "{label}: {value}");
                    continue;
                }
            }
            if let Some(value) = fields.get(key) {
                let value = match *key {
                    "arch_bits" => format!("{value}-bit"),
                    "uptime_in_days" => format!("{value} days"),
                    _ => (*value).to_owned(),
                };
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
    db: u32,
    cluster: bool,
) -> Result<KvOverview, String> {
    let info = call(driver, handle, "info", json!({}));
    let info = if cluster {
        tokio::time::timeout(Duration::from_secs(5), info)
            .await
            .map_err(|_| {
                "Redis Cluster overview timed out. Check cluster availability and retry."
            })??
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
    let slowlog = async {
        let request = call(driver, handle, "slowlog_get", json!({"count":3}));
        if cluster {
            tokio::time::timeout(Duration::from_secs(2), request)
                .await
                .unwrap_or_else(|_| Err("Redis Cluster slow log timed out.".into()))
        } else {
            request.await
        }
    };
    let big_keys = super::overview_big_keys::read(driver, handle, db);
    let (slowlog, big_keys) = tokio::join!(slowlog, big_keys);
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
    Ok(KvOverview {
        summary,
        memory,
        big_keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_summary_formats_sparse_keyspace_in_numeric_order() {
        let data = "# Server\r\nredis_version:8.0\r\nredis_mode:standalone\r\narch_bits:64\r\n# Keyspace\r\ndb10:keys=1\r\ndb2:keys=3\r\n";
        let summary = info_summary(&info_fields(data));
        assert!(summary.contains("Redis version: 8.0"));
        assert!(summary.contains("Mode: standalone"));
        assert!(summary.contains("Architecture: 64"));
        assert!(summary.find("DB 2:").unwrap() < summary.find("DB 10:").unwrap());
        assert!(!summary.contains("Connected clients:"));
    }

    #[test]
    fn summary_formats_unlimited_memory_and_redis_eight_fragmentation_for_react_parity() {
        let fields = info_fields(
            "redis_version:8.0\nmem_fragmentation_ratio_old:1.20\nmaxmemory:0\nmaxmemory_human:0B\nmaxmemory_policy:noeviction",
        );
        let summary = info_summary(&fields);
        assert!(summary.contains("Fragmentation ratio: 1.20"));
        assert!(summary.contains("Eviction policy: noeviction"));
        assert!(summary.contains("maxmemory (no limit): unlimited"));
        assert!(!summary.contains("Max memory: 0B"));
    }

    #[test]
    fn summary_uses_react_server_labels_and_day_units() {
        let fields = info_fields(
            "redis_version:8.4.0\nredis_mode:standalone\narch_bits:64\nuptime_in_days:2\ninstantaneous_ops_per_sec:7\ntotal_commands_processed:19\nused_memory_human:1.50M\nmaxmemory:0\nmaxmemory_policy:noeviction",
        );
        let summary = info_summary(&fields);
        for expected in [
            "Architecture: 64-bit",
            "Uptime: 2 days",
            "Ops / sec: 7",
            "Commands processed: 19",
            "used_memory: 1.50M",
            "maxmemory (no limit): unlimited",
        ] {
            assert!(
                summary.contains(expected),
                "missing {expected:?} from {summary:?}"
            );
        }
    }
    #[test]
    fn memory_uses_exact_fields_and_does_not_treat_missing_as_unlimited() {
        assert_eq!(
            memory(&info_fields(
                "used_memory:3080142\r\nmaxmemory:9999991\r\nused_memory_human:2.94M"
            )),
            KvOverviewMemory {
                used_bytes: Some(3080142),
                max_bytes: Some(9999991)
            }
        );
        assert_eq!(memory(&info_fields("maxmemory:0")).max_bytes, Some(0));
        assert_eq!(
            memory(&info_fields("used_memory_human:1M\nmaxmemory:-1")),
            KvOverviewMemory::default()
        );
        assert_eq!(
            memory(&info_fields("maxmemory:18446744073709551616")).max_bytes,
            None
        );
    }
}
