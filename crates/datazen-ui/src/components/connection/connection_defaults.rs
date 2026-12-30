//! Connection field defaults shared by the live native forms.

/// React `DatabaseTypeMeta.connectionMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionMode {
    Server,
    File,
}

/// React `DatabaseTypeMeta.databaseFieldType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatabaseFieldType {
    Name,
    Path,
    Index,
}

/// Shared defaults for onboarding and the saved connection editor.
#[derive(Clone, Debug)]
pub struct DatabaseTypeMeta {
    pub default_host: &'static str,
    pub default_port: u16,
    pub default_user: &'static str,
    pub default_database: &'static str,
    pub default_ssl_mode: &'static str,
    pub connection_form: &'static str,
    pub connection_mode: ConnectionMode,
    pub database_field_type: DatabaseFieldType,
    pub supports_ssl: bool,
    pub supports_ssh: bool,
    pub read_only: bool,
    pub connection_includes_schema: bool,
    pub default_options: &'static [(&'static str, &'static str)],
}

pub(crate) const DEFAULT_ENGINE: &str = "postgresql";
pub(crate) const LOOPBACK: &str = "127.0.0.1";

/// Shared form defaults. The live driver still owns the port used to connect.
const SERVER: DatabaseTypeMeta = DatabaseTypeMeta {
    default_host: LOOPBACK,
    default_port: 0,
    default_user: "",
    default_database: "",
    default_ssl_mode: "prefer",
    connection_form: "standard",
    connection_mode: ConnectionMode::Server,
    database_field_type: DatabaseFieldType::Name,
    supports_ssl: true,
    supports_ssh: true,
    read_only: false,
    connection_includes_schema: false,
    default_options: &[],
};

pub(crate) const DEFAULT_FORM: DatabaseTypeMeta = DatabaseTypeMeta {
    default_port: 5432,
    default_user: "postgres",
    default_database: "postgres",
    connection_includes_schema: true,
    ..SERVER
};

/// Only the types with known form defaults participate. Unsupported types
/// retain their own drafts and are never coerced to the default engine.
pub fn db_meta(id: &str) -> Option<&'static DatabaseTypeMeta> {
    Some(match id {
        DEFAULT_ENGINE => &DEFAULT_FORM,
        "mysql" => &DatabaseTypeMeta {
            default_port: 3306,
            default_user: "root",
            ..SERVER
        },
        "sqlite" => &DatabaseTypeMeta {
            default_host: "",
            connection_form: "file",
            connection_mode: ConnectionMode::File,
            database_field_type: DatabaseFieldType::Path,
            supports_ssl: false,
            supports_ssh: false,
            ..SERVER
        },
        "redis" => &DatabaseTypeMeta {
            default_port: 6379,
            default_database: "0",
            default_ssl_mode: "disable",
            connection_form: "redis",
            database_field_type: DatabaseFieldType::Index,
            default_options: &[("topology", "standalone")],
            ..SERVER
        },
        "kiwi" => &DatabaseTypeMeta {
            default_port: 8080,
            connection_form: "kiwi",
            ..SERVER
        },
        _ => return None,
    })
}
