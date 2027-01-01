use super::*;

#[test]
fn constants_are_pinned() {
    assert_eq!(THEME_PACK_STYLE_ID, "datazen-theme-pack");
    assert_eq!(WAPP_THEME_PACK_PREFIX, "wapp:");
    assert_eq!(THEME_PACK_CHANGED_EVENT, "datazen:theme-pack-changed");
    assert_eq!(ICON_EXTENSIONS, [".svg", ".webp", ".png"]);
    assert_eq!(MIME_BY_EXT.len(), 5);
}

#[test]
fn pack_ids_round_trip_and_reject_malformed_forms() {
    let id = encode_wapp_theme_pack_id("pub.name", "dark");
    assert_eq!(id, "wapp:pub.name:dark");
    assert_eq!(
        parse_wapp_theme_pack_id(Some(&id)),
        Some(("pub.name".to_owned(), "dark".to_owned()))
    );
    assert_eq!(parse_wapp_theme_pack_id(None), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("dark")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("wapp::dark")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("wapp:name:")), None);
    assert_eq!(
        parse_wapp_theme_pack_id(Some("wapp:name:dark:extra")),
        Some(("name".to_owned(), "dark:extra".to_owned()))
    );
}

#[test]
fn mime_types_are_case_insensitive_and_default_to_octet_stream() {
    assert_eq!(mime_for_path("a/font.WOFF2"), "font/woff2");
    assert_eq!(mime_for_path("icons/logo.svg"), "image/svg+xml");
    assert_eq!(mime_for_path("no-extension"), "application/octet-stream");
    assert_eq!(mime_for_path("a.b/unknown.xyz"), "application/octet-stream");
}

#[test]
fn relative_paths_join_and_pop_without_escaping_the_root() {
    assert_eq!(
        join_relative_path("css", "fonts/a.woff2"),
        "css/fonts/a.woff2"
    );
    assert_eq!(join_relative_path("css", "./a.png"), "css/a.png");
    assert_eq!(join_relative_path("css", "../a.png"), "a.png");
    assert_eq!(join_relative_path("", "a.png"), "a.png");
    assert_eq!(join_relative_path("css", "/a.png"), "a.png");
    assert_eq!(join_relative_path("css", "a/./b/../c.svg"), "css/a/c.svg");
}
