//! Host-facing capabilities declared by a registered database driver.
//!
//! The profile describes optional workflows without making a host infer them
//! from a driver identifier. A missing profile feature means the workflow is
//! unavailable.

use crate::{iter_driver_factories, DriverCategory};
use std::sync::OnceLock;

pub const UNSUPPORTED_SERVER_TRANSFER_PAIR: &str =
    "Server transfer currently supports PostgreSQL and MySQL in either direction.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerProfile {
    pub label: &'static str,
    pub default_schema: Option<&'static str>,
    pub verify_column_modifiers: bool,
}

impl ServerProfile {
    pub fn schema<'a>(&self, configured: Option<&'a str>) -> Option<&'a str> {
        self.default_schema.map(|default| {
            configured
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(default)
        })
    }

    pub fn selected_schema<'a>(
        &self,
        configured: Option<&'a str>,
        database: &str,
        requested: Option<&'a str>,
    ) -> Result<Option<&'a str>, &'static str> {
        match (self.default_schema, requested) {
            (_, None) => Ok(self.schema(configured)),
            (Some(_), Some(name)) if !name.trim().is_empty() => Ok(Some(name)),
            (None, Some(name)) if name == database => Ok(None),
            _ => Err("The selected database scope is unavailable."),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriverHostProfile {
    pub category: Option<DriverCategory>,
    pub file_catalog: Option<&'static str>,
    pub server: Option<ServerProfile>,
    pub migration_target: bool,
    pub index_changes: bool,
    pub transfer_truncate: bool,
    pub transfer_truncate_error: Option<&'static str>,
    pub server_transfer_peer: Option<&'static str>,
    pub reverse_validation_peer: Option<&'static str>,
}

impl DriverHostProfile {
    pub fn is_key_value(&self) -> bool {
        self.category == Some(DriverCategory::KeyValue)
    }

    pub fn validate_transfer_truncate(&self) -> Result<(), &'static str> {
        if self.transfer_truncate {
            Ok(())
        } else if let Some(message) = self.transfer_truncate_error {
            Err(message)
        } else {
            Err("The selected database drivers have no transfer adapter.")
        }
    }

    pub fn validate_workspace_session(&self, schema: Option<&str>) -> Result<(), String> {
        let Some(server) = self.server else {
            return Err("Workspace sessions require a server database driver.".into());
        };
        if server.default_schema.is_some() && schema.is_none_or(|name| name.trim().is_empty()) {
            return Err(format!(
                "{} Wapp sessions require an explicit schema",
                server.label
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisteredDriverProfile {
    pub driver_id: &'static str,
    pub profile: DriverHostProfile,
}

static PROFILES: OnceLock<Vec<RegisteredDriverProfile>> = OnceLock::new();
static MIGRATION_TARGETS: OnceLock<Vec<&'static str>> = OnceLock::new();
static NATIVE_MIGRATION_TARGETS: OnceLock<Vec<RegisteredDriverProfile>> = OnceLock::new();

/// The profiles declared by the driver factories linked into this host.
///
/// Inventory order is retained, with duplicate identifiers resolved by the
/// first admitted factory, matching the driver's registration order.
pub fn registered_driver_profiles() -> &'static [RegisteredDriverProfile] {
    PROFILES
        .get_or_init(|| {
            let mut profiles = Vec::new();
            for factory in iter_driver_factories() {
                if profiles
                    .iter()
                    .any(|entry: &RegisteredDriverProfile| entry.driver_id == factory.driver_id())
                {
                    continue;
                }
                profiles.push(RegisteredDriverProfile {
                    driver_id: factory.driver_id(),
                    profile: factory.host_profile(),
                });
            }
            profiles
        })
        .as_slice()
}

pub fn registered_driver_profile(driver_id: &str) -> Option<&'static DriverHostProfile> {
    registered_driver_profiles()
        .iter()
        .find(|entry| entry.driver_id == driver_id)
        .map(|entry| &entry.profile)
}

pub fn driver_server_profile(driver_id: &str) -> Option<ServerProfile> {
    registered_driver_profile(driver_id)?.server
}

pub fn driver_is_key_value(driver_id: &str) -> bool {
    registered_driver_profile(driver_id).is_some_and(DriverHostProfile::is_key_value)
}

pub fn driver_supports_index_changes(driver_id: &str) -> bool {
    registered_driver_profile(driver_id).is_some_and(|profile| profile.index_changes)
}

pub fn registered_migration_targets() -> &'static [&'static str] {
    MIGRATION_TARGETS.get_or_init(|| {
        registered_driver_profiles()
            .iter()
            .filter(|entry| entry.profile.migration_target)
            .map(|entry| entry.driver_id)
            .collect()
    })
}

pub fn registered_native_migration_targets() -> &'static [RegisteredDriverProfile] {
    NATIVE_MIGRATION_TARGETS.get_or_init(|| {
        registered_driver_profiles()
            .iter()
            .copied()
            .filter(|entry| entry.profile.migration_target)
            .collect()
    })
}

pub fn server_transfer_supported(from: &str, to: &str) -> bool {
    if from == to {
        return false;
    }
    let Some(source) = registered_driver_profile(from) else {
        return false;
    };
    let Some(target) = registered_driver_profile(to) else {
        return false;
    };
    source.server.is_some()
        && target.server.is_some()
        && source.server_transfer_peer == Some(to)
        && target.server_transfer_peer == Some(from)
}

pub fn reverse_validation_required(from: &str, to: &str) -> bool {
    registered_driver_profile(from)
        .is_some_and(|profile| profile.reverse_validation_peer == Some(to))
}

pub fn validate_transfer_truncate(driver_id: &str) -> Result<(), &'static str> {
    registered_driver_profile(driver_id)
        .ok_or("The selected database driver is unavailable.")?
        .validate_transfer_truncate()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_make_no_capability_claims() {
        assert_eq!(
            DriverHostProfile::default(),
            DriverHostProfile {
                category: None,
                file_catalog: None,
                server: None,
                migration_target: false,
                index_changes: false,
                transfer_truncate: false,
                transfer_truncate_error: None,
                server_transfer_peer: None,
                reverse_validation_peer: None,
            }
        );
    }

    #[test]
    fn server_schema_defaults_do_not_redirect_explicit_scopes() {
        let postgres = ServerProfile {
            label: "Database",
            default_schema: Some("public"),
            verify_column_modifiers: true,
        };
        assert_eq!(postgres.schema(Some("  ")), Some("public"));
        assert_eq!(
            postgres.selected_schema(Some("public"), "db", Some("sales")),
            Ok(Some("sales"))
        );
        let flat = ServerProfile {
            default_schema: None,
            ..ServerProfile::default()
        };
        assert_eq!(flat.selected_schema(None, "db", Some("db")), Ok(None));
        assert!(flat.selected_schema(None, "db", Some("other")).is_err());
    }
}
