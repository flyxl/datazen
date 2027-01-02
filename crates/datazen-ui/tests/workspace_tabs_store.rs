
use datazen_ui::workspace_tabs_store::{workspace_tab_key, WorkspaceTab, WorkspaceTabsStore};

fn tab(wapp: &str, page: &str, title: &str) -> WorkspaceTab {
    WorkspaceTab::with_key(wapp, page, title, None, "1.0.0")
}

#[test]
fn the_key_is_the_wapp_and_page_joined_by_a_colon() {
    assert_eq!(workspace_tab_key("w1", "p2"), "w1:p2");
    assert_eq!(workspace_tab_key("app-a", "page:weird"), "app-a:page:weird");
    assert_eq!(workspace_tab_key("", ""), ":");
}

#[test]
fn open_appends_and_activates() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    assert_eq!(store.tabs.len(), 2);
    assert_eq!(store.active_key.as_deref(), Some("w1:p2"));
}

#[test]
fn open_is_idempotent_per_key_and_refreshes_in_place() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    let updated = WorkspaceTab::with_key("w1", "p1", "First (v2)", Some("icon".into()), "2.0.0");
    store.open(updated);
    assert_eq!(store.tabs.len(), 2, "no duplicate tab");
    assert_eq!(store.tabs[0].title, "First (v2)");
    assert_eq!(store.tabs[0].version, "2.0.0");
    assert_eq!(store.tabs[0].icon.as_deref(), Some("icon"));
    assert_eq!(store.tabs[1].title, "Second", "order is kept");
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}

#[test]
fn closing_an_inactive_tab_keeps_the_activation() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    store.close("w1:p1");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.active_key.as_deref(), Some("w1:p2"));
}

#[test]
fn closing_the_active_tab_takes_the_right_neighbor() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    store.open(tab("w1", "p3", "Third"));
    store.activate("w1:p2");
    store.close("w1:p2");
    assert_eq!(store.active_key.as_deref(), Some("w1:p3"), "right neighbor, not the left one");
}

#[test]
fn closing_the_last_active_tab_takes_the_left_neighbor() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    store.open(tab("w1", "p3", "Third"));
    store.close("w1:p3");
    assert_eq!(store.active_key.as_deref(), Some("w1:p2"), "left neighbor");
}

#[test]
fn closing_the_only_tab_leaves_no_active_tab() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.close("w1:p1");
    assert!(store.tabs.is_empty());
    assert_eq!(store.active_key, None);
}

#[test]
fn closing_a_missing_key_is_a_no_op() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.close("no-such-key");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}

#[test]
fn activate_only_moves_to_a_key_that_exists() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "First"));
    store.open(tab("w1", "p2", "Second"));
    store.activate("w1:p1");
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
    store.activate("w1:missing");
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"), "a missing key does not move it");
}

#[test]
fn close_by_wapp_keeps_a_foreign_active_tab_untouched() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w2", "p1", "B"));
    store.open(tab("w1", "p2", "C"));
    store.close_by_wapp("w1");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.tabs[0].title, "B");
    assert_eq!(store.active_key.as_deref(), Some("w2:p1"));
}

#[test]
fn close_by_wapp_follows_the_neighbor_rule_when_the_active_tab_dies() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w1", "p2", "B"));
    store.open(tab("w2", "p1", "C"));
    store.open(tab("w1", "p3", "D"));
    store.close_by_wapp("w1");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.tabs[0].title, "C");
    assert_eq!(store.active_key.as_deref(), Some("w2:p1"));
}

#[test]
fn close_by_wapp_without_any_tab_of_that_app_is_a_no_op() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.close_by_wapp("w9");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}

#[test]
fn close_by_wapp_emptying_the_store_leaves_no_active_tab() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.close_by_wapp("w1");
    assert!(store.tabs.is_empty());
    assert_eq!(store.active_key, None);
}

#[test]
fn open_moves_the_actual_tab_and_replacement_fields() {
    let mut store = WorkspaceTabsStore::default();
    for version in ["1.0.0", "2.0.0"] {
        let tab = WorkspaceTab::with_key("w1", "p1", "Renderer", Some("logo.svg".into()), version);
        let pointers = [
            tab.key.as_ptr(),
            tab.wapp_id.as_ptr(),
            tab.page_id.as_ptr(),
            tab.title.as_ptr(),
            tab.icon.as_ref().unwrap().as_ptr(),
            tab.version.as_ptr(),
        ];
        store.open(tab);
        let installed = &store.tabs[0];
        assert_eq!(
            pointers,
            [
                installed.key.as_ptr(),
                installed.wapp_id.as_ptr(),
                installed.page_id.as_ptr(),
                installed.title.as_ptr(),
                installed.icon.as_ref().unwrap().as_ptr(),
                installed.version.as_ptr(),
            ]
        );
        assert_eq!(installed.version, version);
        assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
        assert_eq!(store.tabs.len(), 1);
    }
}
