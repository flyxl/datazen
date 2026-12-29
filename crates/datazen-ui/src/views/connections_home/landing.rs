//! Populated connections landing, ported from React `ConnectionWorkspaceHome`.

use super::super::home::{
    mcp_promo_bar::{build_mcp_promo_bar, McpPromoVm},
    shortcut_footer::resolved_shortcut_footer,
};
use super::{banners, cards, home_hero, recent};
use crate::state_def::AppState;
use datazen_ui_api::ConnectionProfile;
use rune::tok;
use rune::{col, El, ScrollSpec};

const CONTENT_WIDTH: f32 = 1024.0;

/// React State 3: hero, header, connection cards, recent queries, MCP promo,
/// and shortcut footer inside the same centered, scrollable content column.
pub(super) fn landing(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    connections: Vec<ConnectionProfile>,
) -> El {
    let parity_landing = state.desktop_connections.is_some() && state.connect_loading.is_none();
    let page_width = rune::memo::layout_size("connection-list").map_or(0.0, |[width, _]| width);
    let compact_landing = parity_landing && (page_width == 0.0 || page_width < 447.0);
    let inset_x = if parity_landing && !compact_landing {
        32.0
    } else {
        24.0
    };
    let inset_right = if compact_landing { 34.0 } else { inset_x };
    let inset_y = if compact_landing {
        24.0
    } else if parity_landing {
        32.0
    } else {
        20.0
    };
    let page = col()
        .key("connection-list")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .pl(inset_x)
        .pr(inset_right)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let mut scroll_content = col().w_full().min_w(0.0).pt(inset_y);
    for banner in banners(state, theme, dark) {
        scroll_content = scroll_content.child(banner);
    }
    // The React root testid is carried by the empty and KV states only: the
    // landing already has `connection-list`, and a second `connection-*` key
    // there would be counted as a card by the legacy A1 paging probe.
    let mut content = col()
        .w_full()
        .max_w(CONTENT_WIDTH)
        .self_center()
        .gap(if parity_landing { 20.0 } else { 22.0 })
        .child(home_hero(state, theme, dark, &connections, parity_landing));
    content = content.children(crate::views::hub::home_activity(state, dark));
    if !connections.is_empty() {
        content = content.child(cards::build(state, connections, dark));
    }
    let recent_queries = recent::recent_queries_card(state, dark);
    let recent_queries = if parity_landing {
        recent_queries.mt(5.0)
    } else {
        recent_queries
    };
    let mcp_promo = build_mcp_promo_bar(&McpPromoVm::with_default_command(), state, theme, dark);
    let mcp_promo = if parity_landing {
        mcp_promo.mt(2.5)
    } else {
        mcp_promo
    };
    let content =
        content
            .child(recent_queries)
            .child(mcp_promo)
            .children(resolved_shortcut_footer(
                dark,
                cfg!(target_os = "macos"),
                |action| state.landing_query_binding(action),
            ));
    page.child(scroll_content.child(content).pb(inset_y))
}
