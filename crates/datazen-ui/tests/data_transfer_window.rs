use datazen_ui::i18n::t;

#[test]
fn every_key_the_window_asks_for_exists() {
    for key in [
        "common.dataTransfer",
        "transfer.back",
        "transfer.next",
        "transfer.execute",
        "transfer.cancel",
        "transfer.error",
        "common.ok",
        "migration.verdict.rereview",
        "migration.cancel.unknownJob",
    ] {
        assert!(datazen_ui::i18n::has(key), "the window asks for {key}");
    }
    let _ = t("common.dataTransfer");
}
