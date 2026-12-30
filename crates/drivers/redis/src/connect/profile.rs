//! Strict routing for interactive sessions. Reject unknown topology tags
//! before opening a socket or granting any standalone-only operation.
#[cfg(any(test, feature = "archive"))]
pub mod archive;
pub mod console;
pub mod inspection;
pub mod replies;
pub mod requests;
pub mod slowlog;

use datazen_driver_api::{ConnectionConfig, ConnectionHandle, DatabaseDriver};
use serde_json::json;

/// Display name for sessions handled by this provider.
pub const NAME: &str = "Redis";

pub struct Route {
    pub cluster: bool,
    pub standalone: bool,
    pub database: u32,
}

pub fn database_index(name: &str) -> Option<u32> {
    name.strip_prefix("db")?.parse().ok()
}

impl Route {
    pub fn catalog_name(&self) -> String {
        format!("db{}", self.database)
    }

    pub async fn databases(
        &self,
        driver: &dyn DatabaseDriver,
        handle: &ConnectionHandle,
    ) -> Vec<u32> {
        if self.cluster {
            return vec![0];
        }
        let mut indexes: Vec<u32> = driver
            .get_databases(handle)
            .await
            .unwrap_or_default()
            .iter()
            .filter_map(|s| database_index(s))
            .take(256)
            .collect();
        indexes.push(self.database);
        indexes.sort_unstable();
        indexes.dedup();
        indexes
    }
}

fn route(database: Option<&str>, topology: &str) -> Result<Route, String> {
    let cluster = match topology {
        "standalone" | "sentinel" => false,
        "cluster" => true,
        _ => return Err("Unknown Redis connection topology.".into()),
    };
    let database =
        super::parse::parse_db_index(database).map_err(|_| "Invalid Redis database index.")?;
    if cluster && database != 0 {
        return Err("Redis Cluster uses DB 0 only.".into());
    }
    Ok(Route {
        database,
        cluster,
        standalone: topology == "standalone",
    })
}

pub fn configured_route(config: &ConnectionConfig) -> Result<Route, String> {
    let topology = match config.options.as_ref().and_then(|o| o.get("topology")) {
        Some(value) => value.as_str().ok_or("Unknown Redis connection topology.")?,
        None => "standalone",
    };
    route(config.database.as_deref(), topology)
}

pub struct Profile<'a> {
    pub topology: &'a str,
    pub sentinel_master: &'a str,
    pub nodes: &'a str,
    pub tls_ca: &'a str,
    pub tls_cert: &'a str,
    pub tls_key: &'a str,
    pub tls: bool,
    pub read_only: bool,
}

pub fn apply(config: &mut ConnectionConfig, settings: Profile<'_>) -> Result<(), String> {
    if config.database_type != crate::SETTINGS_KEY {
        return Err("Redis options require a Redis connection.".into());
    }
    let mut options = serde_json::Map::new();
    options.insert("topology".into(), json!(settings.topology));
    if settings.topology != "standalone" {
        let nodes = form_nodes(settings.nodes)?;
        if settings.topology == "sentinel" {
            let master = settings.sentinel_master.trim();
            if master.is_empty() || master.len() > 128 || master.chars().any(char::is_whitespace) {
                return Err("Enter a Sentinel master name without spaces.".into());
            }
            let nodes = if nodes.is_empty() {
                let host = config
                    .host
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or("Enter the Sentinel address.")?;
                let port = config.port.unwrap_or(26379);
                vec![format!("{host}:{port}")]
            } else {
                nodes
            };
            options.insert("sentinelNodes".into(), json!(nodes));
            options.insert("sentinelMasterName".into(), json!(master));
        } else if !nodes.is_empty() {
            options.insert("clusterNodes".into(), json!(nodes));
        }
    }
    if settings.tls {
        let ca = settings.tls_ca.trim();
        let cert = settings.tls_cert.trim();
        let key = settings.tls_key.trim();
        if cert.is_empty() != key.is_empty() {
            return Err("Provide both the Redis client certificate and its private key.".into());
        }
        let mut tls = serde_json::Map::new();
        tls.insert("enabled".into(), json!(true));
        for (name, path) in [("caPath", ca), ("certPath", cert), ("keyPath", key)] {
            if path.len() > 4096 || path.chars().any(char::is_control) {
                return Err("Enter a valid TLS file path.".into());
            }
            if !path.is_empty() {
                tls.insert(name.into(), json!(path));
            }
        }
        options.insert("tls".into(), json!(tls));
    }
    // Match the form's validation order. Publish only a fully valid profile.
    route(config.database.as_deref(), settings.topology)?;
    if settings.tls {
        config.ssl_mode = datazen_driver_api::SslMode::VerifyFull;
    }
    config.options = Some(options);
    config.read_only = settings.read_only;
    Ok(())
}

pub fn form_nodes(input: &str) -> Result<Vec<String>, String> {
    let error =
        || String::from("Enter up to eight node addresses as host:port, separated by commas.");
    let mut nodes = Vec::new();
    for address in input
        .split(',')
        .map(str::trim)
        .filter(|address| !address.is_empty())
    {
        let (host, port) = address.rsplit_once(':').ok_or_else(error)?;
        let domain = !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        let ipv6 = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
        if (!domain && !ipv6)
            || host.len() > 253
            || port.parse::<u16>().map_or(true, |port| port == 0)
        {
            return Err(error());
        }
        if !nodes.iter().any(|node| node == address) {
            if nodes.len() == 8 {
                return Err(error());
            }
            nodes.push(address.to_owned());
        }
    }
    Ok(nodes)
}
