use super::*;
const FAKE: &str = "synthetic-test-only";
#[test]
fn malformed_key_cannot_start_a_worker() {
    for key in ["", " ", "x y", "x\ry", "x\ny", &"x".repeat(4097)] {
        assert!(begin_official_catalog(key.into(), false).is_none());
    }
}
#[test]
fn catalog_actions_are_distinct() {
    let ids = ["gpt-4.1", "ft:gpt-4o:example"].map(String::from);
    assert!(matches!(map_ids(ids.clone(), FAKE, false),Reply::Models(names) if names == ids));
    assert!(matches!(map_ids(ids, FAKE, true), Reply::CatalogReachable));
}
#[test]
fn malformed_or_reflected_data_is_not_displayed() {
    for id in ["", "bad id", "bad\nid", "prefix-synthetic-test-only"] {
        assert!(matches!(
            map_ids([id.into()], FAKE, false),
            Reply::Unavailable
        ));
    }
    assert!(matches!(
        map_ids((0..513).map(|i| format!("m-{i}")), FAKE, false),
        Reply::Unavailable
    ));
}
