//! React `windows/connection/home/` ports, one module per React file.
//!
//! `views/connections_home.rs` composes the live landing page and mounts the
//! MCP promo bar and shortcut footer from here.

pub mod connection_card_list;
pub mod home_hero;
pub mod mcp_promo_bar;
pub mod recent_queries_list;
pub mod shortcut_footer;

fn link_button(key: &str, inset: f32, ink: rune::Color) -> rune::El {
    rune::row()
        .key(key)
        .h(20.0)
        .px(inset)
        .cursor(rune::Cursor::Pointer)
        .hover_group_pointer()
        .child(
            rune::el()
                .pin(Some(inset), None, Some(inset), Some(2.0))
                .h(1.0)
                .fill(ink)
                .group_opacity(0.0, 1.0)
                .a11y_hidden(),
        )
}
