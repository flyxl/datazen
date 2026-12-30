use datazen_ui::i18n::has;

#[test]
fn every_locale_key_the_step_reads_exists() {
    for key in [
        "migrationHistory.syncReconcileNeedsScope",
        "migrationHistory.syncReconcileConfirmScope",
        "sync.profile.name",
        "sync.profile.namePlaceholder",
        "sync.profile.load",
        "sync.profile.select",
        "sync.profile.save",
        "sync.profile.delete",
    ] {
        assert!(has(key), "missing {key}");
    }
}
