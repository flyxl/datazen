//! Guard the zh-CN table the rune views now read through `i18n::t`.
//!
//! The table is generated from the React locale packs at build time, so this
//! module does not pin every string (that would duplicate the packs). It pins
//! the wiring: the table is populated, the keys the views took over resolve to
//! real Chinese text instead of falling back to the key, and `common.save`
//! stays the reference translation. There is deliberately no "no Chinese
//! literal" rule here: later tracks move more strings over step by step, and a
//! blanket ban would block work that is still in flight.

use datazen_ui::i18n::{has, len, t};

#[test]
fn the_zh_cn_table_is_generated_and_populated() {
    assert!(
        len() > 3_000,
        "the zh-CN table holds only {} entries",
        len()
    );
}

#[test]
fn keys_taken_over_by_the_rune_views_resolve() {
    // A sample of the keys the connection views now ask for. A typo or a pack
    // entry dropped in a later edit makes `t` fall back to the key itself, and
    // this assertion catches that here instead of showing a raw key in the UI.
    let keys = [
        "common.importConnections",
        "common.newConnection",
        "connShare.changeImportFile",
        "import.selectFile",
        "newConn.advanced",
        "newConn.connName",
        "newConn.database",
        "newConn.dbType",
        "newConn.password",
        "newConn.port",
        "newConn.selectDbType",
        "newConn.sshJumpHost",
        "newConn.sshJumpPort",
        "newConn.sshJumpUsername",
        "newConn.sshHost",
        "newConn.sshPort",
        "newConn.sshUsername",
        "newConn.tunnel",
        "newConn.tunnelKind",
        "newConn.username",
        // Batch 2: settings sections, the rail, and the navigator title.
        "nav.databases",
        "nav.dashboard",
        "nav.extensions",
        "nav.settings",
        "nav.workflow",
        "nav.workspacePages",
        "settings.appearance",
        "settings.behavior",
        "settings.dataBrowsing",
        "settings.editor",
        "settings.general",
        "settings.logging",
        "settings.mcp.title",
        "settings.mcpClient.title",
        "settings.nav.group.app",
        "settings.nav.group.integration",
        "settings.prompts",
        "settings.title",
        "settings.tunnels.title",
        "common.aiAssistant",
        "query.favorites",
        "query.noFavorites",
        "backup.startBackup",
    ];
    for key in keys {
        assert_ne!(t(key), key, "{key} falls back to the key");
    }
}

#[test]
fn the_reference_translation_is_still_chinese() {
    assert_eq!(t("common.save"), "保存");
}

#[test]
fn an_unknown_key_falls_back_to_the_key() {
    // `t` never returns an empty string for a missing key: the UI shows the key
    // itself, which is how a missed pack entry becomes visible instead of a
    // silently blank label.
    let unknown = "datazen.i18n.guard.no_such_key";
    assert!(!has(unknown), "{unknown} unexpectedly exists in the packs");
    assert_eq!(t(unknown), unknown);
}

#[test]
fn the_two_connection_views_still_ask_for_the_keys_they_took_over() {
    // `every_key_the_ui_asks_for_exists` catches a typo in a call site, but not
    // a revert: hard-coding the label again removes the call and the scan stays
    // green (verified by mutation while auditing commit cb8e3f2b0). Pin the
    // keys to the live entry points and dialogs that display them.
    let connections = concat!(
        include_str!("../src/views/connections.rs"),
        include_str!("../src/components/connection/connection_import_fields.rs")
    );
    let modals = concat!(
        include_str!("../src/views/modals.rs"),
        include_str!("../src/views/navigator/navigator_toolbar.rs"),
        include_str!("../src/components/connection/connection_share_dialog.rs")
    );
    let connection_view = include_str!("../src/views/connections.rs");
    let saved_advanced = include_str!("../src/views/saved_connection_advanced.rs");
    let shared_advanced =
        include_str!("../src/components/connection/connection_advanced_settings.rs");
    let standard_fields = include_str!("../src/components/connection/standard_connection_fields.rs");
    let tunnel_editor = include_str!("../src/views/connection_ssh_preset.rs");
    let shared_ssh = include_str!("../src/components/connection/ssh_tunnel_fields.rs");
    // The live new form chooses its engine in the translated sidebar, not a
    // second free-text engine field. Saved edits mount the shared Advanced
    // control with real draft options, and supported hosts mount real tunnel
    // fields instead of the removed placeholder controls.
    assert!(modals.contains(".sidebar(connection_type_sidebar("));
    assert!(modals.contains("connections::connection_form_fields("));
    assert!(connection_view.contains("saved_advanced::view("));
    assert!(connection_view.contains(".chain(saved_advanced)"));
    assert!(saved_advanced.contains(".build_advanced("));
    assert!(connection_view.contains(".supports_native_saved_ssh()"));
    assert!(connection_view.contains("connection_ssh_preset::view("));
    assert!(tunnel_editor.contains("SshTunnelFields::<AppState>::new("));
    // Both the target and jump SSH field labels must still be translations.
    // Their shared carrier selects the key dynamically rather than using a
    // literal t("...") call in the connection window.
    let ssh_without_spaces: String = shared_ssh.split_whitespace().collect();
    for suffix in ["Host", "Port", "Username"] {
        let call = format!(
            "t(ifjump{{\"newConn.sshJump{suffix}\"}}else{{\"newConn.ssh{suffix}\"}})"
        );
        assert!(ssh_without_spaces.contains(&call), "missing translated SSH {suffix}");
    }
    let files: [(&str, &str, &[&str]); 5] = [
        (
            "views/connections.rs",
            connections,
            &[
                "connShare.changeImportFile",
                "connShare.browseFile",
                "newConn.connName",
                "newConn.database",
                "newConn.host",
                "newConn.port",
                "newConn.password",
                "newConn.username",
            ],
        ),
        (
            "components/connection/connection_advanced_settings.rs",
            shared_advanced,
            &["newConn.advanced", "newConn.tunnel"],
        ),
        (
            "components/connection/standard_connection_fields.rs",
            standard_fields,
            &["newConn.host", "newConn.port", "newConn.database", "newConn.username", "newConn.password"],
        ),
        (
            "views/connection_ssh_preset.rs",
            tunnel_editor,
            &["newConn.tunnelKind", "newConn.savedTunnel"],
        ),
        (
            "views/modals.rs",
            modals,
            &[
                "common.importConnections",
                "common.newConnection",
                "newConn.selectDbType",
            ],
        ),
    ];
    for (file, source, keys) in files {
        for key in keys {
            let call = format!("t(\"{key}\")");
            assert!(
                source.contains(&call),
                "{file} no longer asks for {call}; update this guard if the wiring moved"
            );
        }
    }
}

#[test]
fn the_connection_form_renders_translated_labels() {
    // Render the real dialog and read the laid-out text: the connection name
    // label keeps its required marker next to the translated name, the database
    // field shows the pack text, and no key falls through to the screen.
    let mut runtime = datazen_ui::test_support::runtime();
    runtime.state.open_connection_dialog();
    runtime.frame(0.0);
    assert!(
        runtime.find("connection-dialog").is_some(),
        "the connection dialog is laid out"
    );
    let texts: Vec<String> = runtime
        .elements()
        .into_iter()
        .filter_map(|element| element.text)
        .collect();
    for expected in ["连接名称 *", "数据库名"] {
        assert!(
            texts.iter().any(|text| text == expected),
            "the form does not show {expected:?}; it shows {texts:?}"
        );
    }
    assert!(
        !texts
            .iter()
            .any(|text| text.starts_with("newConn.") || text.starts_with("common.")),
        "a translation key fell through to the screen: {texts:?}"
    );
}

#[test]
fn the_settings_and_navigation_views_still_ask_for_their_keys() {
    use datazen_ui::settings_state::{SETTINGS_NAV_GROUPS, SETTINGS_SECTIONS};

    // Test the compiled navigation catalog so changes to its declaration
    // syntax cannot hide missing keys or a section bound to the wrong label.
    assert_eq!(
        SETTINGS_SECTIONS.map(|s| (s.id, s.label_key, s.group)),
        [
            ("general", "settings.general", "app"),
            ("appearance", "settings.appearance", "app"),
            ("dataBrowsing", "settings.dataBrowsing", "app"),
            ("editor", "settings.editor", "app"),
            ("behavior", "settings.behavior", "app"),
            ("logging", "settings.logging", "app"),
            ("ai", "common.aiAssistant", "integration"),
            ("prompts", "settings.prompts", "integration"),
            ("mcpServer", "settings.mcp.title", "integration"),
            ("mcpClient", "settings.mcpClient.title", "integration"),
            ("tunnels", "settings.tunnels.title", "integration"),
            ("extensions", "settings.extensions.title", "integration"),
        ]
    );
    assert_eq!(
        SETTINGS_NAV_GROUPS,
        [
            ("app", "settings.nav.group.app"),
            ("integration", "settings.nav.group.integration"),
        ]
    );
    // Pin the call sites, not just the table: reverting a label to its English
    // literal removes the `t(...)` call and the key scan stays green. The
    // settings nav reads its labels from `SETTINGS_SECTIONS`, so pin the keys
    // there and the two calls that resolve them.
    let settings = concat!(
        include_str!("../src/views/settings.rs"),
        include_str!("../src/views/transfer_forms.rs"),
        include_str!("../src/views/settings/settings_content.rs"),
        include_str!("../src/views/settings/data_browsing_live.rs"),
        include_str!("../src/views/settings/data_browsing_live/row_limits.rs")
    );
    let types = include_str!("../src/types.rs");
    let navigation = include_str!("../src/views/navigator/navigator_toolbar.rs");
    let favorites = concat!(
        include_str!("../src/views/workspace.rs"),
        include_str!("../src/views/workspace/query_library.rs"),
        include_str!("../src/views/query/query_sidebar_section/favorites.rs"),
    );
    let files: [(&str, &str, &[&str]); 4] = [
        (
            "views/settings.rs",
            settings,
            &[
                "t(group_label)",
                "t(section.label_key)",
                "t(\"settings.title\")",
                "t(\"common.save\")",
                "t(\"backup.startBackup\")",
            ],
        ),
        (
            "views/workspace/query_library.rs and live Favorites row",
            favorites,
            &[
                "Favorites => \"query.favorites\"",
                "t(label_key(panel))",
                "t(\"query.noFavorites\")",
                "t(\"common.delete\")",
            ],
        ),
        (
            "types.rs",
            types,
            &[
                "t(\"nav.databases\")",
                "t(\"nav.workspacePages\")",
                "t(\"nav.settings\")",
                "t(\"nav.dashboard\")",
                "t(\"nav.workflow\")",
                "t(\"nav.extensions\")",
            ],
        ),
        ("views/navigation.rs", navigation, &["t(\"nav.databases\")"]),
    ];
    for def in datazen_ui::settings_state::SETTINGS_SECTIONS {
        assert_ne!(datazen_ui::i18n::t(def.label_key), def.label_key);
    }
    for (file, source, needles) in files {
        for needle in needles {
            assert!(
                source.contains(needle),
                "{file} no longer contains {needle}; update this guard if the wiring moved"
            );
        }
    }
}
