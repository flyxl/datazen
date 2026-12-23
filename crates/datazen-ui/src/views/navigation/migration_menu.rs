use crate::components::menu_bar::product_feature_enabled;
use crate::i18n::t;
use crate::native_transfer_state::{MigrationSource, NativeTool};
use crate::state_def::AppState;
use crate::ui::menu::Item;

const TOOLS: [(&str, NativeTool, &str); 3] = [
    ("dataTransfer", NativeTool::Transfer, "common.dataTransfer"),
    (
        "schemaDiff",
        NativeTool::SchemaDiff,
        "schemaTree.compareSchema",
    ),
    (
        "dataSync",
        NativeTool::SyncPreview,
        "schemaTree.compareData",
    ),
];

fn supported(state: &AppState) -> bool {
    state.desktop.supports_native_transfer()
        && state.desktop_connections.as_ref().is_some_and(|profiles| {
            profiles.iter().any(|profile| {
                state.desktop_connection.as_deref() == Some(profile.id.as_str())
                    && matches!(profile.engine.as_str(), "sqlite" | "postgresql" | "mysql")
            })
        })
}

pub(crate) fn available(state: &AppState) -> bool {
    supported(state)
        && TOOLS
            .iter()
            .any(|(feature, _, _)| product_feature_enabled(feature))
}

pub(crate) fn items(
    state: &AppState,
    consume_current: impl Fn(&mut AppState) -> Option<MigrationSource> + Clone + 'static,
) -> Vec<Item<AppState>> {
    if !supported(state) {
        return Vec::new();
    }
    TOOLS
        .into_iter()
        .filter(|(feature, _, _)| product_feature_enabled(feature))
        .map(|(feature, action, label)| {
            let consume_current = consume_current.clone();
            Item::new(t(label)).on_select_tx(move |state, tx| {
                let Some(source) = consume_current(state) else {
                    return;
                };
                if !supported(state) || !product_feature_enabled(feature) {
                    return;
                }
                #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
                crate::app::native_sync_window::open_for_migration_context(
                    state, tx, action, source,
                );
                #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
                let _ = (tx, action, source);
            })
        })
        .collect()
}
