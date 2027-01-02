
use datazen_ui::workspace_tabs_store::{workspace_tab_key, WorkspaceTab, WorkspaceTabsStore};

fn tab(wapp: &str, page: &str, title: &str) -> WorkspaceTab {
    WorkspaceTab::with_key(wapp, page, title, None, "1.0.0")
}

#[test]
fn audit_distinct_wapps_sharing_a_page_have_distinct_keys() {
    assert_eq!(tab("w1", "shared", "A").key, "w1:shared");
    assert_eq!(tab("w2", "shared", "B").key, "w2:shared");
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "shared", "A"));
    store.open(tab("w2", "shared", "B"));
    assert_eq!(store.tabs.len(), 2, "same page id under two wapps is two tabs");
    assert_eq!(workspace_tab_key("w1", "shared"), workspace_tab_key("w2", "shared").replace("w2", "w1"));
}

#[test]
fn audit_closing_the_first_active_tab_takes_the_right_neighbor() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w1", "p2", "B"));
    store.activate("w1:p1");
    store.close("w1:p1");
    assert_eq!(store.active_key.as_deref(), Some("w1:p2"));
    assert_eq!(store.tabs.len(), 1);
}

#[test]
fn audit_closing_an_active_middle_tab_takes_the_right_not_the_left_neighbor() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w1", "p2", "B"));
    store.open(tab("w1", "p3", "C"));
    store.open(tab("w1", "p4", "D"));
    store.activate("w1:p2");
    store.close("w1:p2");
    assert_eq!(store.active_key.as_deref(), Some("w1:p3"));
}

#[test]
fn audit_a_close_storm_empties_the_store_and_the_activation() {
    let mut store = WorkspaceTabsStore::default();
    for n in 1..=5 {
        store.open(tab("w1", &format!("p{n}"), &format!("T{n}")));
    }
    store.close("w1:p3");
    store.close("w1:p1");
    store.close("w1:p5");
    store.close("w1:none");
    assert_eq!(store.tabs.len(), 2);
    assert_eq!(store.active_key.as_deref(), Some("w1:p4"));
    store.close("w1:p4");
    store.close("w1:p2");
    assert!(store.tabs.is_empty());
    assert_eq!(store.active_key, None);
    store.open(tab("w1", "p1", "A"));
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}

#[test]
fn audit_close_by_wapp_falls_left_when_the_right_slot_is_out_of_range() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w2", "p1", "B"));
    store.open(tab("w2", "p2", "C"));
    store.close_by_wapp("w2");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"), "the left neighbor");
}

#[test]
fn audit_close_by_wapp_takes_the_right_slot_by_first_removed_index() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w2", "p1", "B"));
    store.open(tab("w1", "p2", "C"));
    store.open(tab("w2", "p2", "D"));
    store.activate("w1:p2");
    store.close_by_wapp("w1");
    assert_eq!(store.active_key.as_deref(), Some("w2:p1"));
}

#[test]
fn audit_close_by_wapp_picks_the_right_slot_not_the_left_when_both_exist() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w2", "p1", "B"));
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w2", "p2", "D"));
    store.open(tab("w1", "p2", "C"));
    store.activate("w1:p2");
    store.close_by_wapp("w1");
    assert_eq!(store.active_key.as_deref(), Some("w2:p2"));
}

#[test]
fn audit_close_by_wapp_with_no_active_tab_uses_the_neighbor_rule() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.open(tab("w2", "p1", "B"));
    store.open(tab("w1", "p2", "C"));
    store.close("w1:p2");
    assert_eq!(store.active_key.as_deref(), Some("w2:p1"));
    store.close_by_wapp("w2");
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.tabs[0].title, "A");
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}

#[test]
fn audit_open_after_close_by_wapp_re_adds_fresh_tabs() {
    let mut store = WorkspaceTabsStore::default();
    store.open(tab("w1", "p1", "A"));
    store.close_by_wapp("w1");
    store.open(tab("w1", "p1", "A (new)"));
    assert_eq!(store.tabs.len(), 1);
    assert_eq!(store.tabs[0].title, "A (new)");
    assert_eq!(store.active_key.as_deref(), Some("w1:p1"));
}
