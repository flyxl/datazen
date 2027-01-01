use super::*;

#[test]
fn same_titles_cannot_change_the_selected_kind_or_retarget_closed_tabs() {
    let mut tabs = Tabs::new();
    let table = tabs.open(TabKind::Table, "orders").unwrap();
    let query = tabs.open(TabKind::Query, "orders").unwrap();
    assert_eq!(tabs.selected_query(), tabs.get(query));
    assert!(tabs.selected_table().is_none());
    let object = tabs.open(TabKind::Object, "orders").unwrap();
    assert!(tabs.selected_query().is_none() && tabs.selected_table().is_none());
    assert!(tabs.close(object) && tabs.close(query));
    assert!(tabs.get(query).is_none());
    assert_eq!(tabs.selected_table().map(|t| t.id), Some(table));
    assert!(tabs.clear_selection());
    assert!(tabs.selected_table().is_none() && tabs.selected_query().is_none());
    assert!(tabs.get(table).is_some());
}

#[test]
fn opening_two_tables_selects_the_second_and_closing_it_returns_to_the_first() {
    let mut tabs = Tabs::new();
    let first = tabs.open(TabKind::Table, "customers").unwrap();
    let second = tabs.open(TabKind::Table, "orders").unwrap();
    assert_eq!(tabs.tabs().len(), 2);
    assert_eq!(tabs.selected().map(|tab| tab.id), Some(second));
    assert!(tabs.close(second));
    assert_eq!(tabs.tabs().len(), 1);
    assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
    assert_eq!(tabs.selected().map(|tab| tab.kind), Some(TabKind::Table));
}

#[test]
fn blank_titles_and_unknown_ids_do_not_change_the_open_set() {
    let mut tabs = Tabs::new();
    assert!(tabs.open(TabKind::Query, "  ").is_none());
    let id = tabs.open(TabKind::Query, " draft ").unwrap();
    assert_eq!(tabs.selected().unwrap().title, "draft");
    assert!(!tabs.select(id + 9));
    assert_eq!(tabs.selected().unwrap().id, id);
    assert!(!tabs.close(id + 9));
    assert_eq!(tabs.tabs().len(), 1);
}

#[test]
fn bound_identifiers_keep_spaces_while_ordinary_titles_are_trimmed() {
    let mut tabs = Tabs::new();
    let mut target = crate::NativeStructureTarget {
        connection: "test".into(),
        session: 7,
        database: "db".into(),
        schema: "main".into(),
        table: " orders ".into(),
    };
    let bound = tabs.open_bound_table(&target).unwrap();
    assert_eq!(tabs.selected().unwrap().title, " orders ");
    let regular = tabs.open(TabKind::Table, &target.table).unwrap();
    assert_eq!(tabs.selected().unwrap().title, "orders");
    assert_ne!(regular, bound);
    target.table.clear();
    assert!(tabs.open_bound_table(&target).is_none());
    assert_eq!(tabs.selected().unwrap().id, regular);
    assert!(tabs.select(bound));
    assert_eq!(tabs.selected().unwrap().title, " orders ");
}

#[test]
fn clearing_selection_keeps_open_tabs_and_can_select_them_again() {
    let mut tabs = Tabs::new();
    let first = tabs.open(TabKind::Query, "draft").unwrap();
    let second = tabs.open(TabKind::Table, "customers").unwrap();

    assert!(tabs.clear_selection());
    assert_eq!(tabs.tabs().len(), 2);
    assert!(tabs.selected().is_none());
    assert!(!tabs.clear_selection());
    assert!(tabs.select(first));
    assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
    assert!(tabs.close(second));
    assert_eq!(tabs.selected().map(|tab| tab.id), Some(first));
}
