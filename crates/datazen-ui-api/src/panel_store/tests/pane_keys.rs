use crate::{
    is_pane_key_of_panel, pane_id_of_pane_key, pane_key, pane_keys_of_panel, panel_id_of_pane_key,
    DEFAULT_PANE_ID,
};

#[test]
fn default_pane_uses_the_bare_panel_id() {
    assert_eq!(pane_key("p1", None), "p1");
    assert_eq!(pane_key("p1", Some("main")), "p1");
    assert_eq!(pane_key("p1", Some("left")), "p1::left");
}

#[test]
fn keys_split_back_into_panel_and_pane() {
    assert_eq!(panel_id_of_pane_key("p1"), "p1");
    assert_eq!(pane_id_of_pane_key("p1"), DEFAULT_PANE_ID);
    assert_eq!(panel_id_of_pane_key("p1::left"), "p1");
    assert_eq!(pane_id_of_pane_key("p1::left"), "left");
}

#[test]
fn panel_keys_are_filtered_in_input_order() {
    let keys = [
        "p1".to_owned(),
        "p2".to_owned(),
        "p1::left".to_owned(),
        "p12".to_owned(),
    ];
    assert_eq!(pane_keys_of_panel(&keys, "p1"), ["p1", "p1::left"]);
    assert!(!is_pane_key_of_panel("p12", "p1"));
    assert!(is_pane_key_of_panel("p1::left", "p1"));
}
