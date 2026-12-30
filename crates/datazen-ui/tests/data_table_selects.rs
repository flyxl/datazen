use datazen_ui::i18n::has;

#[test]
fn ported_strings_are_real_locale_keys() {
    let keys = [
        "defaultSort.panelLabel",
        "defaultSort.inherit",
        "defaultSort.primaryKeyAsc",
        "defaultSort.primaryKeyDesc",
        "defaultSort.primaryKeyDescUnavailable",
        "defaultSort.none",
        "tableView.shortcut.hint",
        "tableView.shortcut.enterEdit",
        "tableView.shortcut.extendSelection",
        "tableView.shortcut.moveByPage",
        "tableView.shortcut.moveToEdge",
        "tableView.shortcut.selectAllRows",
        "tableView.shortcut.quickLook",
        "tableView.shortcut.tabLeavesGrid",
    ];
    for key in keys {
        assert!(has(key), "{key} is missing from the zh-CN locale");
    }
}
