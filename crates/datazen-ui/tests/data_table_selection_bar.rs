use datazen_ui::i18n::has;

#[test]
fn every_i18n_key_the_bar_uses_exists_in_the_locale_pack() {
    for key in [
        "common.selectAll",
        "dataTable.selected",
        "common.rows",
        "dataTable.selectionSummary",
        "dataTable.deleteRow",
        "export.export",
        "common.loading",
    ] {
        assert!(has(key), "{key} is missing from the zh-CN locale");
    }
}
