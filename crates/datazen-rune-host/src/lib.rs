//! The native desktop host for the shared Rune UI.
//!
//! The demo process (`datazen-rune` in `datazen-ui`) opens the in-memory
//! world. This host injects [`LiveAdapter`], which runs the native use cases
//! against the file repositories and the driver registry.

mod ai_memory;
mod ai_profiles;
pub mod backend;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod binary_file_save;
pub mod dashboards;
pub mod favorites;
pub mod history;
#[cfg(unix)]
mod history_disk;
mod installed_language_packs;
pub mod jobs;
#[cfg(unix)]
mod json_spans;
pub mod live;
mod live_tunnels;
pub mod logging;
#[cfg(all(target_os = "linux", any(test, feature = "native-ai-context-durable")))]
mod native_ai_context_approval;
#[cfg(all(target_os = "linux", any(test, feature = "native-ai-context-portal")))]
mod native_ai_context_directory;
mod native_ai_context_files;
#[cfg(all(target_os = "linux", any(test, feature = "native-ai-context-portal")))]
mod native_ai_context_open;
#[cfg(all(target_os = "linux", feature = "native-ai-context-portal"))]
mod native_ai_context_portal;
#[cfg(all(
    target_os = "linux",
    any(
        test,
        feature = "native-ai-context-portal",
        feature = "native-settings-skill-inventory"
    )
))]
mod native_ai_context_selected_dir;
mod native_approval_bridge;
pub mod native_mcp;
mod native_mcp_client;
#[cfg(target_os = "linux")]
pub mod native_mcp_consent;
#[cfg(feature = "native-sql-formatter")]
pub mod native_sql_format;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub mod onboarding_sample;
pub mod profile_archive;
#[cfg(unix)]
mod saved_delete_controller;
#[cfg(unix)]
mod saved_object_filter_controller;
pub mod secrets;
pub mod settings;
pub mod snippets;
#[cfg(target_os = "linux")]
pub mod startup_diagnostics_consent;
pub mod store;
mod strict_json;
pub mod tray;
mod wapp_action;
#[cfg(target_os = "macos")]
mod wapp_bridge_runtime;
mod wapp_listing;
#[cfg(target_os = "macos")]
pub use wapp_bridge_runtime::NativeWappBridgeDependencies;
#[cfg(target_os = "macos")]
pub mod wapp_pages;
mod wapp_review;
mod workflow_run_history;

pub use dashboards::{FileDashboardStore, FileWorkflowStore};
pub use history::{FileMigrationRuns, FileQueryHistory};
pub use jobs::HostJobs;
pub use live::LiveAdapter;
pub use settings::FileSettingsRepository;
pub use store::FileConnectionRepository;

use std::path::PathBuf;

/// Trusted identity for this single-tenant process and its background worker.
fn host_request_context() -> &'static datazen::shared::context::RequestContext {
    use datazen::shared::{
        context::RequestContext,
        id::{ClientInstanceId, OrganizationId, PrincipalId, RequestId},
    };
    static CONTEXT: std::sync::LazyLock<RequestContext> = std::sync::LazyLock::new(|| {
        // scope-gate: rune-composition-root
        RequestContext::new(
            OrganizationId::new("desktop"),
            PrincipalId::new("datazen-native"),
            None,
            ClientInstanceId::new("datazen-native"),
            RequestId::new("datazen-native"),
            None,
        )
    });
    &CONTEXT
}

fn host_connection_scope() -> datazen::connection::ConnectionScope {
    datazen::connection::ConnectionScope::new(host_request_context().organization_id.as_str())
}

/// The connection store's path: `DATAZEN_NATIVE_CONNECTIONS` when set, else
/// `connections.json` under `${XDG_DATA_HOME:-$HOME/.local/share}/datazen-native`.
pub fn default_connections_path() -> PathBuf {
    if let Ok(path) = std::env::var("DATAZEN_NATIVE_CONNECTIONS") {
        return PathBuf::from(path);
    }
    let base = match std::env::var("XDG_DATA_HOME") {
        Ok(xdg) => PathBuf::from(xdg),
        Err(_) => {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            PathBuf::from(home).join(".local").join("share")
        }
    };
    base.join("datazen-native").join("connections.json")
}

mod dropped_sql;
