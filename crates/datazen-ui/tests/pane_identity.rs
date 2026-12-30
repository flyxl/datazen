//! Pane identity, ownership and ordering.

use datazen_ui::pane_keys::{
    is_pane_key_of_panel, pane_args, pane_id_of_pane_key, pane_key, pane_keys_of_panel,
    panel_id_of_pane_key, resolve_focused_pane_id, DEFAULT_PANE_ID,
};

// -- paneKeys.ts -------------------------------------------------------------

#[test]
fn the_default_pane_keeps_the_bare_panel_id() {
    assert_eq!(pane_key("panel-q-1", None), "panel-q-1");
    assert_eq!(pane_key("panel-q-1", Some(DEFAULT_PANE_ID)), "panel-q-1");
    assert_eq!(pane_key("panel-q-1", Some("split-2")), "panel-q-1::split-2");
}

#[test]
fn composite_keys_decompose_back_to_their_owners() {
    assert_eq!(panel_id_of_pane_key("panel-q-1"), "panel-q-1");
    assert_eq!(panel_id_of_pane_key("panel-q-1::split-2"), "panel-q-1");
    assert_eq!(pane_id_of_pane_key("panel-q-1"), DEFAULT_PANE_ID);
    assert_eq!(pane_id_of_pane_key("panel-q-1::split-2"), "split-2");
    // The separator finds its first occurrence only.
    assert_eq!(panel_id_of_pane_key("p::a::b"), "p");
    assert_eq!(pane_id_of_pane_key("p::a::b"), "a::b");
}

#[test]
fn panel_membership_covers_every_pane() {
    assert!(is_pane_key_of_panel("panel-q-1", "panel-q-1"));
    assert!(is_pane_key_of_panel("panel-q-1::split-2", "panel-q-1"));
    assert!(!is_pane_key_of_panel("panel-q-2::split-2", "panel-q-1"));
    // The panel id cannot contain the separator, but a foreign pane
    // id that embeds one still belongs to its own panel.
    assert!(!is_pane_key_of_panel("panel-q-1", "panel-q-1::split-2"));
}

#[test]
fn pane_keys_of_panel_keeps_the_callers_map_order() {
    let keys = vec![
        "panel-b",
        "panel-a::s1",
        "panel-a",
        "panel-a::s2",
        "panel-c",
    ];
    assert_eq!(
        pane_keys_of_panel(keys, "panel-a"),
        vec![
            "panel-a::s1".to_owned(),
            "panel-a".to_owned(),
            "panel-a::s2".to_owned(),
        ],
        "every pane of the panel, in the order the map iterates"
    );
}

#[test]
fn pane_args_and_the_focused_pane_resolution() {
    // The un-split call appends NOTHING at all (not an explicit
    // undefined — the pre-split contract).
    assert!(pane_args(None).is_empty());
    assert!(pane_args(Some(DEFAULT_PANE_ID)).is_empty());
    assert_eq!(pane_args(Some("split-2")), vec!["split-2"]);

    // Nullish, not truthy: null/undefined resolve to the default pane.
    assert_eq!(resolve_focused_pane_id(None), DEFAULT_PANE_ID);
    assert_eq!(resolve_focused_pane_id(Some("split-2")), "split-2");
    assert_eq!(resolve_focused_pane_id(Some("")), "");
}
