//! Static UI metadata shared by the connection list, workbench, workflows
//! and backup window. These are presentation defaults, not authorization
//! to issue a command. The live driver owns runtime capabilities.
use crate::ui::badge::BadgeTone;

/// The three five-option profiles share the same options and ordering.
#[derive(Clone, Copy)]
pub(crate) enum BackupProfile {
    MySql,
    Postgres,
    Standard,
    ClickHouse,
}

struct Metadata {
    label: &'static str,
    badge: (&'static str, BadgeTone),
    backup: Option<BackupProfile>,
    multi_database: bool,
}

/// Use exact registry keys. Callers accepting connection aliases normalize
/// explicitly, so an alias alone does not unlock backup or database selection.
fn metadata(key: &str) -> Option<Metadata> {
    use BackupProfile::*;
    use BadgeTone::*;
    let (label, badge, backup, multi_database) = match key {
        "mysql" => ("MySQL", ("My", Warning), Some(MySql), true),
        "mariadb" => ("MariaDB", ("Ma", Warning), Some(MySql), true),
        "doris" => ("Doris", ("Do", Warning), Some(MySql), true),
        "starrocks" => ("StarRocks", ("Sr", Warning), Some(MySql), true),
        "manticore" => ("ManticoreSearch", ("Mc", Warning), Some(MySql), true),
        "ob_oracle" => ("OceanBase (Oracle)", ("Ob", Warning), Some(MySql), true),
        "postgresql" => ("PostgreSQL", ("Pg", Accent), Some(Postgres), true),
        "questdb" => ("QuestDB", ("Qd", Accent), Some(Postgres), true),
        "cloudberry" => ("Cloudberry", ("Cb", Accent), Some(Postgres), true),
        "sqlite" => ("SQLite", ("Lt", Success), Some(Standard), false),
        "rqlite" => ("RQLite", ("Rq", Accent), Some(Standard), false),
        "turso" => ("Turso / libSQL", ("Tu", Success), Some(Standard), false),
        "sqlserver" => ("SQL Server", ("Ss", Danger), Some(Standard), true),
        "clickhouse" => ("ClickHouse", ("Ch", Warning), Some(ClickHouse), true),
        "duckdb" => ("DuckDB", ("Dk", Accent), Some(Standard), false),
        "redis" => ("Redis", ("Rd", Danger), None, false),
        "mongodb" => ("MongoDB", ("Mb", Success), None, true),
        "elasticsearch" => ("Elasticsearch", ("Es", Warning), None, false),
        "hbase" => ("HBase", ("Hb", Warning), None, false),
        "influxdb" => ("InfluxDB", ("If", Warning), None, false),
        "vector" => ("Vector DB", ("Vc", Success), None, false),
        "victoriametrics" => ("VictoriaMetrics", ("Vm", Accent), None, false),
        _ => return None,
    };
    Some(Metadata {
        label,
        badge,
        backup,
        multi_database,
    })
}

pub(crate) fn registered_label(key: &str) -> Option<&'static str> {
    metadata(key).map(|meta| meta.label)
}

pub fn db_label(key: &str) -> String {
    registered_label(key).unwrap_or(key).to_owned()
}

pub fn db_badge_meta(key: &str) -> (&'static str, BadgeTone) {
    metadata(key).map_or(("DB", BadgeTone::Neutral), |meta| meta.badge)
}

pub(crate) fn backup_profile(key: &str) -> Option<BackupProfile> {
    metadata(key)?.backup
}

/// React's workflow selector exposes (hasMultiDatabase, domain field).
/// The domain-only entry has no registered badge or backup profile.
pub fn db_registry_meta(key: &str) -> Option<(bool, bool)> {
    if key == "kiwi" {
        return Some((true, true));
    }
    metadata(key)?.multi_database.then_some((true, false))
}

pub(crate) fn canonical_db_type(database_type: &str) -> String {
    let engine = database_type.to_ascii_lowercase();
    match engine.as_str() {
        "pg" | "postgres" => "postgresql".into(),
        "sqlite3" => "sqlite".into(),
        "mongo" => "mongodb".into(),
        "mssql" => "sqlserver".into(),
        _ => engine,
    }
}

/// Extra preflight for an exact engine key. This cannot authorize execution.
/// The live attachment must still match before review and again at dispatch.
pub(crate) struct StatementReview {
    pub owner_error: &'static str,
    pub statement_error: &'static str,
    pub transaction_error: &'static str,
    pub is_transaction: fn(&str) -> bool,
}

pub(crate) fn statement_review(engine: &str) -> Option<&'static StatementReview> {
    match engine {
        "sqlite" => Some(&StatementReview {
            owner_error: "Could not verify the current SQLite query owner.",
            statement_error: "Could not verify the selected SQLite statement.",
            transaction_error: "Transaction-control SQL is unavailable in this SQLite editor because it cannot guarantee the same database session across runs.",
            is_transaction: crate::support::sql_dialects::sqlite_transaction_control,
        }),
        _ => None,
    }
}

/// Only the literal warning accepts connection aliases. It never grants
/// access to execution, review, or a session.
pub(crate) fn quoted_literal_hint(engine: &str, sql: &str) -> Option<&'static str> {
    match canonical_db_type(engine).as_str() {
        "postgresql" if crate::support::sql_dialects::suspicious_double_quoted_value(sql) => {
            Some("query.postgresDoubleQuoteHint")
        }
        _ => None,
    }
}

/// Connection cards and the picker use a smaller set of named badges
/// than the workflow and backup registries. Aliases are presentation only.
fn connection_badge(key: &str) -> Option<(&'static str, f32)> {
    let key = canonical_db_type(key);
    let hue = match key.as_str() {
        "postgresql" => 256.0,
        "sqlite" | "mongodb" => 152.0,
        "mysql" | "mariadb" => 58.0,
        "redis" => 25.0,
        "sqlserver" => 220.0,
        "clickhouse" => 300.0,
        "duckdb" => 80.0,
        _ => return None,
    };
    Some((registered_label(&key)?, hue))
}

pub fn engine_label(engine: &str) -> String {
    let lower = engine.to_lowercase();
    if let Some((label, _)) = connection_badge(&lower) {
        return label.to_owned();
    }
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn engine_hue(engine: &str) -> f32 {
    if let Some((_, hue)) = connection_badge(engine) {
        return hue;
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in engine.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    (hash % 360) as f32
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[test]
    fn aliases_share_badges_without_granting_registered_capabilities() {
        for (alias, key) in [
            ("pg", "postgresql"),
            ("POSTGRES", "postgresql"),
            ("SQLite3", "sqlite"),
            ("Mongo", "mongodb"),
            ("MSSQL", "sqlserver"),
        ] {
            assert_eq!(engine_label(alias), db_label(key));
            assert_eq!(engine_hue(alias), engine_hue(key));
            assert!(backup_profile(alias).is_none());
            assert!(db_registry_meta(alias).is_none());
        }
        assert_eq!(engine_label(""), "");
        assert_eq!(engine_label("ÉCHANTILLON"), "Échantillon");
        assert_eq!(engine_label("turso"), "Turso");
    }
}
