//! Keep the translation guards attached to the components that now own the labels.
pub fn check() {
    let sites: &[(&str, &[&str])] = &[
        (
            include_str!("../../src/sql_editor/find_dock.rs"),
            &["resultFind.replaceNext"],
        ),
        (
            include_str!("../../src/ui/select.rs"),
            &["select.noMatches"],
        ),
        (
            include_str!("../../src/views/connections_home.rs"),
            &["conn.connecting", "common.importConnections"],
        ),
        (
            include_str!("../../src/views/content_status_bar.rs"),
            &["connWin.fields"],
        ),
        (
            include_str!("../../src/views/home/connection_card_list.rs"),
            &[
                "connWin.home.connections.showing",
                "connWin.home.connections.noMatch",
                "connWin.home.status.connected",
                "conn.connecting",
                "common.importConnections",
                "connWin.home.connections.connect",
                "connWin.home.connections.filter",
                "connWin.home.connections.open",
                "connWin.home.connections.showAll",
                "connWin.home.connections.showLess",
                "connWin.home.status.offline",
            ],
        ),
        (
            include_str!("../../src/views/home/home_hero.rs"),
            &[
                "connWin.home.selectConnectionTitle",
                "connWin.home.hero.subtitleConnections",
                "connWin.home.hero.subtitleGroups",
                "connWin.home.hero.subtitleTypes",
            ],
        ),
        (
            include_str!("../../src/views/navigation/connection_menu.rs"),
            &["common.newQuery", "main.ctx.disconnect"],
        ),
        (
            include_str!("../../src/views/navigator/navigator_tree_row.rs"),
            &["main.noConnections", "schema.loadTablesFailed"],
        ),
        (
            include_str!("../../src/views/query/query_editor_section/toolbar.rs"),
            &["query.running"],
        ),
        (
            include_str!("../../src/views/result_workspace/native_result_find.rs"),
            &["resultFind.openLabel"],
        ),
        (
            include_str!("../../src/views/result_workspace/result_workspace.rs"),
            &["chart.viewChart", "chart.viewTable"],
        ),
        (
            include_str!("../../src/views/structure/connected_columns.rs"),
            &["filter.apply"],
        ),
        (
            include_str!("../../src/views/tools_ops.rs"),
            &["valueSearch.start"],
        ),
        (
            include_str!("../../src/views/workspace.rs"),
            &["query.nativeExecuteShortcut.idleLinux"],
        ),
        (
            include_str!("../../src/views/workspace/query_toolbar.rs"),
            &[
                "common.cancel",
                "explain.title",
                "query.beginTx",
                "query.commitTx",
                "query.format",
                "query.rollbackTx",
                "query.run",
                "query.nativeExecuteShortcut.runningModR",
            ],
        ),
    ];
    for (source, keys) in sites {
        for key in *keys {
            let call = format!("t(\"{key}\")");
            assert!(
                source
                    .lines()
                    .any(|line| !line.trim_start().starts_with("//") && line.contains(&call)),
                "missing translation call {call}"
            );
        }
    }
}
