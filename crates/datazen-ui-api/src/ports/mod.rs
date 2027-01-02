
use super::*;

mod ai;
mod application;
mod backup;
mod connection;
mod dashboard;
mod dashboard_editor;
mod dashboard_query;
mod export;
mod extension;
mod key_value;
mod localization;
mod mcp;
mod preferences;
mod query;
mod schema;
mod sql_workspace;
mod table;
mod transfer;
mod tunnel;
mod workflow;

pub use ai::AiPort;
pub use application::ApplicationPort;
pub use backup::{BackupPort, BackupWindowProfile, BackupWindowSession, NativeBackupSource};
pub use connection::{ConnectionDriverCatalogStatus, ConnectionPort};
pub use dashboard::DashboardPort;
pub use dashboard_editor::DashboardEditorPort;
pub use dashboard_query::DashboardQueryPort;
pub use export::ExportPort;
pub use extension::ExtensionPort;
pub use key_value::KeyValuePort;
pub use localization::LocalizationPort;
pub use mcp::McpPort;
pub use preferences::{
    EditorPreferenceChange, EditorPreferenceStatus, EditorPreferenceValues, EditorPreferences, LanguagePreferencePhase, LanguagePreferenceStatus, PreferencesPort,
    ShellAppearance,
};
pub use query::QueryPort;
pub use schema::SchemaPort;
pub use sql_workspace::SqlWorkspacePort;
pub use table::TablePort;
pub use transfer::TransferPort;
pub use tunnel::TunnelPort;
pub use workflow::WorkflowPort;

pub trait DesktopAdapter:
    AiPort
    + ApplicationPort
    + BackupPort
    + ConnectionPort
    + DashboardPort
    + DashboardEditorPort
    + DashboardQueryPort
    + ExportPort
    + ExtensionPort
    + KeyValuePort
    + LocalizationPort
    + McpPort
    + PreferencesPort
    + QueryPort
    + SchemaPort
    + SqlWorkspacePort
    + TablePort
    + TransferPort
    + TunnelPort
    + WorkflowPort
{
    fn begin_job(&mut self, _job: AdapterJob) -> bool {
        false
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        Vec::new()
    }

    fn host_job_progress(&self, _job: u64) -> Option<ProgressSnapshot> {
        None
    }

    fn stop_host_job(&self, _job: u64) -> Result<(), String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

#[macro_export]
macro_rules! default_desktop_ports {
    ($adapter:ty $(, except $($provided:ident),+ $(,)?)?) => {
        const _: () = {
            macro_rules! default_port {
                $($(($provided) => {};)*)?
                ($port:ident) => { impl $crate::ports::$port for $adapter {} };
            }
            default_port!(AiPort);
            default_port!(ApplicationPort);
            default_port!(BackupPort);
            default_port!(DashboardPort);
            default_port!(DashboardEditorPort);
            default_port!(DashboardQueryPort);
            default_port!(ExportPort);
            default_port!(ExtensionPort);
            default_port!(KeyValuePort);
            default_port!(LocalizationPort);
            default_port!(McpPort);
            default_port!(PreferencesPort);
            default_port!(QueryPort);
            default_port!(SchemaPort);
            default_port!(SqlWorkspacePort);
            default_port!(TransferPort);
            default_port!(TunnelPort);
            default_port!(WorkflowPort);
        };
    };
}
