use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use crate::SslMode;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ConnectionMode {
        Server => "server",
        File => "file",
        Url => "url",
    }
}

pub const DB_TYPE_POPULARITY_ORDER: [&str; 26] = [
    "mysql",
    "postgresql",
    "mariadb",
    "sqlite",
    "redis",
    "mongodb",
    "sqlserver",
    "clickhouse",
    "doris",
    "starrocks",
    "ob_oracle",
    "elasticsearch",
    "duckdb",
    "questdb",
    "cloudberry",
    "turso",
    "rqlite",
    "influxdb",
    "victoriametrics",
    "hbase",
    "manticore",
    "vector",
    "kiwi",
    "presto",
    "trino",
    "superset",
];

pub const DEFAULT_MAX_DATABASE_INDEX: u32 = 15;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseTypeMeta {
    pub label: String,
    pub short_label: String,
    pub icon_bg: String,
    pub quote_char: String,
    pub connection_mode: ConnectionMode,
    pub default_ssl_mode: Option<SslMode>,
    pub default_host: String,
    pub default_port: u32,
}

impl Default for DatabaseTypeMeta {
    fn default() -> Self {
        Self {
            label: String::new(),
            short_label: String::new(),
            icon_bg: String::new(),
            quote_char: "\"".to_owned(),
            connection_mode: ConnectionMode::Server,
            default_ssl_mode: None,
            default_host: String::new(),
            default_port: 0,
        }
    }
}

pub type SqlValueEscaper = dyn Fn(&Value) -> String;

pub struct DatabaseRegistry {
    entries: HashMap<String, DatabaseTypeMeta>,
    icons: HashMap<String, String>,
    icon_parents: HashMap<String, String>,
    escapers: HashMap<String, Rc<SqlValueEscaper>>,
}

impl DatabaseRegistry {
    pub fn new(
        entries: Vec<(String, DatabaseTypeMeta)>,
        icons: Vec<(String, String)>,
        icon_parents: Vec<(String, String)>,
        escapers: Vec<(String, Rc<SqlValueEscaper>)>,
    ) -> Self {
        Self {
            entries: entries.into_iter().collect(),
            icons: icons.into_iter().collect(),
            icon_parents: icon_parents.into_iter().collect(),
            escapers: escapers.into_iter().collect(),
        }
    }

    pub fn register_metas(&mut self, metas: Vec<(String, DatabaseTypeMeta)>) {
        for (key, meta) in metas {
            self.entries.insert(key, meta);
        }
    }

    pub fn get(&self, db_type: &str) -> Option<&DatabaseTypeMeta> {
        self.entries.get(db_type)
    }

    pub fn driver_icons(&self) -> HashMap<String, String> {
        self.icons.clone()
    }

    pub fn driver_icon_parents(&self) -> HashMap<String, String> {
        self.icon_parents.clone()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for DatabaseRegistry {
    fn default() -> Self {
        Self::new(Vec::new(), Vec::new(), Vec::new(), Vec::new())
    }
}

pub trait PopularityValue {
    fn value(&self) -> &str;
}

impl PopularityValue for String {
    fn value(&self) -> &str {
        self.as_str()
    }
}

fn popularity_rank(value: &str) -> usize {
    DB_TYPE_POPULARITY_ORDER
        .iter()
        .position(|entry| *entry == value)
        .unwrap_or(usize::MAX)
}

pub fn sort_db_types_by_popularity<T: PopularityValue + Clone>(items: &[T]) -> Vec<T> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| {
        popularity_rank(a.value())
            .cmp(&popularity_rank(b.value()))
            .then_with(|| a.value().to_lowercase().cmp(&b.value().to_lowercase()))
    });
    sorted
}

pub fn escape_ident(name: &str, db_type: Option<&str>, registry: &DatabaseRegistry) -> String {
    let quote = match db_type.filter(|value| !value.is_empty()) {
        Some(db_type) => registry
            .get(db_type)
            .map_or("\"", |meta| meta.quote_char.as_str()),
        None => "\"",
    };
    match quote {
        "`" => format!("`{}`", name.replace('`', "``")),
        "\"" => format!("\"{}\"", name.replace('"', "\"\"")),
        "[" => format!("[{}]", name.replace(']', "]]")),
        _ => name.to_owned(),
    }
}

fn quote_sql(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub fn default_escape_sql_value(value: &Value) -> String {
    match value {
        Value::Null => "NULL".to_owned(),
        Value::Number(number) => match number.as_f64() {
            Some(number) if number.fract() == 0.0 => format!("{number:.0}"),
            Some(number) => number.to_string(),
            None => number.to_string(),
        },
        Value::Bool(flag) => if *flag { "TRUE" } else { "FALSE" }.to_owned(),
        Value::String(text) => quote_sql(text),
        Value::Array(_) | Value::Object(_) => {
            let text = serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned());
            quote_sql(&text)
        }
    }
}

pub enum EscapeSqlValue {
    Default,
    Custom(Rc<SqlValueEscaper>),
}

impl EscapeSqlValue {
    pub fn escape(&self, value: &Value) -> String {
        match self {
            EscapeSqlValue::Default => default_escape_sql_value(value),
            EscapeSqlValue::Custom(escaper) => escaper(value),
        }
    }
}

pub fn get_escape_sql_value(db_type: Option<&str>, registry: &DatabaseRegistry) -> EscapeSqlValue {
    if let Some(db_type) = db_type.filter(|value| !value.is_empty()) {
        if let Some(escaper) = registry.escapers.get(db_type) {
            return EscapeSqlValue::Custom(escaper.clone());
        }
    }
    EscapeSqlValue::Default
}

pub fn get_db_label(db_type: &str, registry: &DatabaseRegistry) -> String {
    registry
        .get(db_type)
        .map_or_else(|| db_type.to_owned(), |meta| meta.label.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DbIconInfo {
    pub label: String,
    pub bg: String,
}

pub fn get_db_icon(db_type: &str, registry: &DatabaseRegistry) -> DbIconInfo {
    match registry.get(db_type) {
        Some(meta) => DbIconInfo {
            label: meta.short_label.clone(),
            bg: meta.icon_bg.clone(),
        },
        None => DbIconInfo {
            label: "DB".to_owned(),
            bg: "bg-gray-500".to_owned(),
        },
    }
}

pub fn get_driver_icon_map(registry: &DatabaseRegistry) -> HashMap<String, String> {
    registry.driver_icons()
}

pub fn get_driver_icon_parents(registry: &DatabaseRegistry) -> HashMap<String, String> {
    registry.driver_icon_parents()
}

pub fn normalize_index_database_field(s: &str, max_index: u32) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return "0".to_owned();
    }
    let parsed = trimmed.parse::<u128>().unwrap_or(u128::MAX);
    parsed.min(max_index as u128).to_string()
}

pub fn normalize_index_database_field_default(s: &str) -> String {
    normalize_index_database_field(s, DEFAULT_MAX_DATABASE_INDEX)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshTunnelAddr {
    pub enabled: bool,
    pub host: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionAddrInput {
    pub database_type: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database: Option<String>,
    pub ssh_tunnel: Option<SshTunnelAddr>,
}

pub fn format_connection_addr(conn: &ConnectionAddrInput, registry: &DatabaseRegistry) -> String {
    if let Some(meta) = registry.get(&conn.database_type) {
        match meta.connection_mode {
            ConnectionMode::File => {
                return conn.database.clone().unwrap_or_else(|| meta.label.clone());
            }
            ConnectionMode::Url => {
                return conn.host.clone().unwrap_or_else(|| meta.label.clone());
            }
            ConnectionMode::Server => (),
        }
    }
    let has_ssh = conn
        .ssh_tunnel
        .as_ref()
        .is_some_and(|tunnel| tunnel.enabled);
    let host = conn.host.as_deref().unwrap_or("");
    let database = conn.database.as_deref().unwrap_or("");
    if has_ssh {
        let tunnel_host = conn
            .ssh_tunnel
            .as_ref()
            .map_or("", |tunnel| tunnel.host.as_str());
        return format!("{tunnel_host} → {host} : {database}");
    }
    format!("{host} : {database}")
}

#[cfg(test)]
mod tests;
