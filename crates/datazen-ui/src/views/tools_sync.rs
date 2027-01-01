//! Data tools are supplied by the host, never by the sample workspace.

use crate::state_def::AppState;
use crate::ui::prelude::*;
use rune::tok;

pub fn tools_page(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    if state.desktop.supports_native_transfer() {
        return super::native_transfer::view(state, theme, dark, layer);
    }
    if let Some(operation) = state.desktop.rune_web_tool_target() {
        return super::rune_web_tool_page::view(state, theme, operation);
    }
    let mut page = layout::stack("tools-page", 8.0).child(
        typography::label(theme, t("migration.hostUnavailable"))
            .key("migration-host-unavailable")
            .wrap(),
    );
    // Older adapters may provide live Value Search without migration IO.
    // Never offer it for the stand-alone sample-only MemoryWorkspace.
    if state.desktop_catalog.is_some() && state.desktop_connection.is_some() {
        page = page.child(super::tools_ops::value_search_tool(state, theme, dark));
    }
    page
}
