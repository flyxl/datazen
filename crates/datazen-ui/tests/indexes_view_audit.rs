//! Independent audit for T448: `IndexesView` port.
//!
//! Pin exact driver capability-driven method choices, true disabled review
//! and the pure name helpers/error behavior. SQL comes from the live driver.

use datazen_sql::schema::StructureCapabilities;
use datazen_ui::views::indexes_view::{
    index_method_label, suggested_index_name, IndexesAction, IndexesViewState, ERROR_KEY,
};

#[test]
fn actual_driver_capabilities_supply_the_only_method_values() {
    let mut state = IndexesViewState::default();
    state.accept_capabilities(StructureCapabilities {
        create_index: true,
        index_type: true,
        index_methods: vec![
            "gin".into(),
            "driver_custom".into(),
            "btree".into(),
            "hash".into(),
            "gist".into(),
        ],
        ..Default::default()
    });
    assert_eq!(
        state.methods().collect::<Vec<_>>(),
        ["gin", "driver_custom", "btree", "hash", "gist"]
    );
    assert_eq!(state.index_type, "btree");
    for (method, label) in [
        ("btree", "B-Tree"),
        ("hash", "Hash"),
        ("gin", "GIN"),
        ("gist", "GiST"),
        ("driver_custom", "driver_custom"),
    ] {
        assert_eq!(index_method_label(method), label);
    }
    state.reduce(&IndexesAction::SetMethod("driver_custom".into()), "users");
    assert_eq!(state.index_type, "driver_custom");
    state.reduce(&IndexesAction::SetMethod("not_offered".into()), "users");
    assert_eq!(state.index_type, "driver_custom");
    state.accept_capabilities(StructureCapabilities {
        create_index: true,
        index_type: true,
        index_methods: vec!["btree".into(), "B-Tree".into()],
        ..Default::default()
    });
    assert_eq!(state.method_label("btree"), "btree");
    assert_eq!(state.method_label("B-Tree"), "B-Tree");
}

#[test]
fn unsupported_or_fixed_drivers_cannot_invent_a_method_or_review() {
    for caps in [
        StructureCapabilities::default(),
        StructureCapabilities {
            create_index: false,
            index_type: true,
            index_methods: vec!["hash".into()],
            ..Default::default()
        },
        StructureCapabilities {
            create_index: true,
            index_type: true,
            index_methods: Vec::new(),
            ..Default::default()
        },
    ] {
        let mut state = IndexesViewState::default();
        state.accept_capabilities(caps);
        state.selected_cols.push("id".into());
        assert!(state.methods().next().is_none());
        assert!(state.ready_draft("users").is_none());
        assert!(state.current_review("users").is_none());
    }
    let mut state = IndexesViewState::default();
    state.accept_capabilities(StructureCapabilities {
        create_index: true,
        index_type: false,
        index_methods: vec!["ignored".into()],
        ..Default::default()
    });
    assert_eq!(state.methods().collect::<Vec<_>>(), ["btree"]);
    assert_eq!(state.index_type, "btree");
    state.selected_cols.push("id".into());
    assert!(state.ready_draft("users").is_some());
    // Real driver planning and exact quoting are verified in Host / database
    // integration, not reconstructed as a second dialect implementation here.
    assert!(state.current_review("users").is_none());
}

#[test]
fn suggested_and_effective_names_follow_the_react_helpers() {
    assert_eq!(suggested_index_name("  users  ", &[]), "idx_users");
    assert_eq!(suggested_index_name("   ", &[]), "idx_table");
    assert_eq!(
        suggested_index_name("users", &["email".to_owned(), "id".to_owned()]),
        "idx_users_email_id"
    );

    let mut state = IndexesViewState::default();
    state.index_name = rune::TextEdit::new("  ".to_owned());
    state.selected_cols = vec!["email".to_owned()];
    assert_eq!(
        state.effective_name("users"),
        "idx_users_email",
        "blank typed name falls back to the auto name"
    );
    state.index_name = rune::TextEdit::new(" custom ".to_owned());
    assert_eq!(state.effective_name("users"), "custom");
}

#[path = "indexes_view/connected_fixture.rs"]
mod connected_fixture;

#[test]
fn load_failure_falls_back_to_the_translated_message_and_clears_both_lists() {
    use connected_fixture::{structure, Mounted, MIN, TABLE};
    let mut actual = Mounted::loaded(MIN, false, structure());
    assert!(actual.has("index-row-0"));
    actual
        .rt
        .update(|state, _| state.begin_structure_read(TABLE));
    actual.rt.frame(0.0);
    assert!(actual.has("idx-loading"));
    actual.deliver(Err(String::new()));
    assert_eq!(ERROR_KEY, "idx-error");
    actual.expect_text("idx-error-text", datazen_ui::i18n::t("indexes.loadFailed"));
    assert!(!actual.has("index-row-0"));
    let entry = &actual.rt.state.structures[TABLE];
    assert!(!entry.loading && entry.data.is_none());
    actual.press("idx-retry");
    actual.deliver(Err("boom".into()));
    actual.expect_text("idx-error-text", "boom");
    assert!(actual.rt.state.structures[TABLE].data.is_none());
}
