use datazen_ui::i18n::{has, t};

#[test]
fn every_error_boundary_key_resolves() {
    for key in [
        "common.error",
        "common.close",
        "common.retry",
        "common.copy",
        "backend.unknownError",
    ] {
        assert!(has(key), "{key} is missing from the locale packs");
        assert_ne!(t(key), key, "{key} echoes instead of translating");
    }
}
