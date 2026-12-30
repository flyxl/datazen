//! Pane identity, ownership and ordering.

use datazen_ui::pane_keys::{
    pane_id_of_pane_key, pane_key, pane_keys_of_panel, panel_id_of_pane_key,
    resolve_focused_pane_id, DEFAULT_PANE_ID,
};

/// The key space round-trips: every key the builder builds decomposes
/// back to its owner and pane, and the default pane is exactly the
/// bare id.
#[test]
fn every_built_key_round_trips() {
    for (panel, pane) in [
        ("panel-q-1", None),
        ("panel-q-1", Some("s1")),
        ("p", Some("a::b")),
    ] {
        let key = pane_key(panel, pane);
        assert_eq!(panel_id_of_pane_key(&key), panel);
        let expected_pane = pane.unwrap_or(DEFAULT_PANE_ID);
        assert_eq!(pane_id_of_pane_key(&key), expected_pane);
        assert_eq!(
            resolve_focused_pane_id(pane),
            expected_pane,
            "the focused-pane resolution agrees with the decomposition"
        );
    }
}

/// `pane_keys_of_panel` returns the panel's OWN keys only, and the
/// caller's order is the output order (a JS Map's iteration).
#[test]
fn pane_keys_of_panel_filters_strictly() {
    let keys = vec![
        "panel-a",
        "panel-ab",
        "panel-a::s1",
        "panel-b",
        "panel-a::s2",
    ];
    let out = pane_keys_of_panel(keys, "panel-a");
    assert_eq!(
        out,
        vec![
            "panel-a".to_owned(),
            "panel-a::s1".to_owned(),
            "panel-a::s2".to_owned(),
        ],
        "panel-ab is a different panel, not a prefix match"
    );
}
