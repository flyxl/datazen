pub fn check() {
    migration_sites();
    let cards = include_str!("../../src/views/home/connection_card_list.rs");
    for key in [
        "connWin.home.status.connected",
        "connWin.home.status.offline",
        "connWin.home.connections.connect",
    ] {
        assert!(
            !cards.contains(&format!("t(\"{key}\")")),
            "obsolete card label {key}"
        );
    }
    let status = include_str!("../../src/components/query/query_execution_status.rs");
    assert!(status
        .lines()
        .any(|line| line.trim() == r#"Self::Running => "query.running","#));
    assert!(status.lines().any(|line| line
        .trim_start()
        .starts_with("text(t(vm.phase.label_key()))")));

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
            include_str!("../../src/views/connection_workspace_home.rs"),
            &["connWin.home.status.connected"],
        ),
        (
            cards,
            &[
                "connWin.home.connections.showing",
                "connWin.home.connections.noMatch",
                "conn.connecting",
                "common.importConnections",
                "connWin.home.connections.clearFilter",
                "connWin.home.connections.filter",
                "connWin.home.connections.open",
                "connWin.home.connections.showAll",
                "connWin.home.connections.showLess",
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

fn migration_sites() {
    fn compact(source: &str) -> String {
        source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
            .collect()
    }
    fn action(source: &str, id: &str, caption: &str) {
        let expected = format!("\"{id}\",t(\"{caption}\")");
        assert!(
            source.contains(&expected),
            "{id} lost localized label {caption}"
        );
        assert!(
            super::ZH_CN.iter().any(|(key, _)| *key == caption),
            "{caption} missing from locale"
        );
    }
    let transfer = compact(include_str!(
        "../../src/views/native_transfer/wizard_transfer_dialogs.rs"
    ));
    action(
        &transfer,
        "data-transfer-execute-confirm-cancel",
        "common.cancel",
    );
    action(
        &transfer,
        "data-transfer-execute-confirm-proceed",
        "transfer.execute",
    );
    let objects = compact(include_str!(
        "../../src/views/native_transfer/wizard_database.rs"
    ));
    action(&objects, "data-transfer-select-all", "common.selectAll");
    action(&objects, "data-transfer-deselect-all", "common.deselectAll");
    assert!(
        !objects.contains("\"Selectall\""),
        "literal Select all in the real object selector"
    );
    let mapping = compact(include_str!("../../src/views/data_sync/mapping_panel.rs"));
    assert!(mapping.contains(r#".label(t("sync.includeTable"))"#));
    assert!(mapping.contains(r#"t("common.schemaDiff")"#));
    assert!(mapping.contains(r#"t("common.dataTransfer")"#));
    for key in [
        "sync.includeTable",
        "common.schemaDiff",
        "common.dataTransfer",
    ] {
        assert!(
            super::ZH_CN.iter().any(|(locale, _)| *locale == key),
            "{key} missing from locale"
        );
    }

    let wizard = compact(include_str!("../../src/views/native_transfer/wizard.rs"));
    let navigation = compact(include_str!(
        "../../src/views/native_transfer/wizard_navigation.rs"
    ));
    assert!(navigation.contains(
        r#"Self::SyncPreview=>wizard!("data-sync","sync","common.dataSyncTitle",DataSync"#
    ));
    assert!(wizard.contains(r#"letnext_caption_key=format!("{}.next",tool.wizard().domain);"#));
    assert!(wizard.contains(r#"letnext_caption=t(&next_caption_key);"#));
    assert!(wizard.contains(r#"(_,Endpoints|Setup)=>(next_key,next_caption,"#));
    assert!(wizard.contains(r#"(NativeTool::SyncPreview,Compare)=>(next_key,next_caption,"#));
    action(&wizard, "native-sync-compare", "sync.next");
    action(&wizard, "native-schema-compare", "schemaDiff.next");

    let sync = compact(include_str!(
        "../../src/views/native_transfer/wizard_sync.rs"
    ));
    assert!(sync.contains(r#"label(t("sync.nativeSqlPreview"),dark)"#));
    action(&sync, "data-sync-refresh-sql", "sync.refreshPreview");
    action(&sync, "data-sync-execute", "sync.execute");
    let confirm = compact(include_str!(
        "../../src/views/native_transfer/wizard_sync/dialogs.rs"
    ));
    action(
        &confirm,
        "data-sync-execute-confirm-cancel",
        "common.cancel",
    );
    action(&confirm, "data-sync-confirm-execute", "sync.execute");
}
