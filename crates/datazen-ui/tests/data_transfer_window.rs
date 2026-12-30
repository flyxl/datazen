use datazen_ui::i18n::t;

#[test]
fn every_key_the_window_asks_for_exists() {
    // The chrome title and the buttons' labels resolve (React 1081 and
    // the footer's labels).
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
