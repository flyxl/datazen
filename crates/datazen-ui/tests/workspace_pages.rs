
use std::rc::Rc;

use datazen_ui::views::wapp_page_shell::WorkspaceTabVm;
use datazen_ui::views::workspace_pages::{
    build_workspace_tab, derive_workspace_pages, open_wapp_page, workspace_tab_key,
    OpenPageEventPayload, OpenWorkspaceTabSlot, WAPPS_OPEN_PAGE_EVENT,
};
use datazen_ui::views::{WappPageSummaryVm, WAPP_API_VERSION};
use datazen_ui_api::types::wapp::WappSummary;

fn page(id: &str, title: &str) -> WappPageSummaryVm {
    WappPageSummaryVm {
        id: id.into(),
        title: title.into(),
        icon: None,
    }
}

fn page_with_icon(id: &str, title: &str, icon: &str) -> WappPageSummaryVm {
    WappPageSummaryVm {
        icon: Some(icon.into()),
        ..page(id, title)
    }
}

fn wapp(id: &str, name: &str, enabled: bool, pages: Vec<WappPageSummaryVm>) -> WappSummary {
    WappSummary {
        id: id.into(),
        name: name.into(),
        version: "1.2.0".into(),
        api_version: WAPP_API_VERSION,
        author: Some("Acme".into()),
        description: Some("Compare bills against quotas".into()),
        icon: Some("package-icon.png".into()),
        enabled,
        permissions: Vec::new(),
        pages,
        themes: Vec::new(),
        ai_tools: None,
    }
}

fn bill_audit() -> WappSummary {
    wapp(
        "acme.bill-audit",
        "Bill Audit",
        true,
        vec![
            page_with_icon("quota-check", "Quota Check", "quota.svg"),
            page("history", "History"),
        ],
    )
}

fn open_log() -> (Vec<WorkspaceTabVm>, OpenWorkspaceTabSlot<Vec<WorkspaceTabVm>>) {
    (Vec::new(), Rc::new(|tabs: &mut Vec<WorkspaceTabVm>, tab| tabs.push(tab)))
}


#[test]
fn event_name_mirrors_the_backend_protocol() {
    assert_eq!(WAPPS_OPEN_PAGE_EVENT, "wapps:open-page");
}


#[test]
fn derives_enabled_wapp_pages_in_install_order() {
    let wapps = vec![
        wapp("corp.disabled", "Disabled", false, vec![page("p", "P")]),
        bill_audit(),
        wapp("corp.themes", "Themes", true, Vec::new()),
        wapp("corp.data-sync", "Data Sync", true, vec![page("sync", "Sync")]),
    ];
    let pages = derive_workspace_pages(&wapps);
    let keys: Vec<&str> = pages.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "acme.bill-audit:quota-check",
            "acme.bill-audit:history",
            "corp.data-sync:sync",
        ]
    );
}

#[test]
fn derive_on_an_empty_or_barren_list_is_empty() {
    assert!(derive_workspace_pages(&[]).is_empty());
    assert!(derive_workspace_pages(&[wapp("corp.themes", "Themes", true, Vec::new())]).is_empty());
}

#[test]
fn entry_maps_the_page_and_wapp_fields() {
    let wapp = bill_audit();
    let pages = derive_workspace_pages(std::slice::from_ref(&wapp));
    assert_eq!(pages.len(), 2);

    let quota = &pages[0];
    assert_eq!(quota.wapp_id, "acme.bill-audit");
    assert_eq!(quota.page_id, "quota-check");
    assert_eq!(quota.title, "Quota Check");
    assert_eq!(quota.icon.as_deref(), Some("quota.svg"));
    assert_eq!(quota.version, "1.2.0");
    assert_eq!(quota.author.as_deref(), Some("Acme"));
    assert_eq!(quota.description.as_deref(), Some("Compare bills against quotas"));

    assert_eq!(pages[1].icon, None);
}

#[test]
fn page_projection_borrows_the_exact_installed_owner_and_fallback_title() {
    let mut source = bill_audit();
    source.pages[1].title.clear();
    let entries = derive_workspace_pages(std::slice::from_ref(&source));
    let page = &source.pages[0];
    let first = &entries[0];
    for (actual, expected) in [
        (first.wapp_id, source.id.as_str()),
        (first.page_id, page.id.as_str()),
        (first.title, page.title.as_str()),
        (first.version, source.version.as_str()),
        (first.icon.unwrap(), page.icon.as_deref().unwrap()),
        (first.author.unwrap(), source.author.as_deref().unwrap()),
        (first.description.unwrap(), source.description.as_deref().unwrap()),
    ] {
        assert_eq!(actual, expected);
        assert!(std::ptr::eq(actual.as_ptr(), expected.as_ptr()));
    }
    assert!(std::ptr::eq(entries[1].title.as_ptr(), source.name.as_ptr()));
    assert_eq!(entries[1].icon, None);
    assert_eq!(entries[1].key, workspace_tab_key(&source.id, &source.pages[1].id));
}

#[test]
fn empty_page_title_falls_back_to_the_wapp_name() {
    let wapp = wapp(
        "acme.sparse",
        "Sparse",
        true,
        vec![page("untitled", ""), page("blank", " ")],
    );
    let pages = derive_workspace_pages(std::slice::from_ref(&wapp));
    assert_eq!(pages[0].title, "Sparse");
    assert_eq!(pages[1].title, " ");
}

#[test]
fn tab_key_is_wapp_id_colon_page_id() {
    assert_eq!(workspace_tab_key("acme.bill-audit", "quota-check"), "acme.bill-audit:quota-check");
}


#[test]
fn build_workspace_tab_carries_the_tab_fields_and_drops_the_rest() {
    let wapp = bill_audit();
    let tab = build_workspace_tab(&wapp, &wapp.pages[0]);
    assert_eq!(
        tab,
        WorkspaceTabVm {
            key: "acme.bill-audit:quota-check".into(),
            wapp_id: "acme.bill-audit".into(),
            page_id: "quota-check".into(),
            title: "Quota Check".into(),
            icon: Some("quota.svg".into()),
            version: "1.2.0".into(),
        }
    );
    let entry = &derive_workspace_pages(std::slice::from_ref(&wapp))[0];
    assert_eq!(tab.key, entry.key);
    assert_eq!(tab.title, entry.title);
    assert_eq!(tab.icon.as_deref(), entry.icon);
    assert_eq!(tab.version, entry.version);
}


#[test]
fn open_without_a_page_id_opens_the_first_page() {
    let wapps = vec![bill_audit()];
    let (mut opened, open) = open_log();
    assert!(open_wapp_page(&wapps, "acme.bill-audit", None, &open, &mut opened));
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].page_id, "quota-check");
    assert_eq!(opened[0].key, "acme.bill-audit:quota-check");
}

#[test]
fn open_with_an_empty_page_id_opens_the_first_page() {
    let wapps = vec![bill_audit()];
    let (mut opened, open) = open_log();
    assert!(open_wapp_page(&wapps, "acme.bill-audit", Some(""), &open, &mut opened));
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].page_id, "quota-check");
}

#[test]
fn open_resolves_the_named_page() {
    let wapps = vec![bill_audit()];
    let (mut opened, open) = open_log();
    assert!(open_wapp_page(&wapps, "acme.bill-audit", Some("history"), &open, &mut opened));
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].page_id, "history");
    assert_eq!(opened[0].title, "History");
}

#[test]
fn open_refuses_and_opens_nothing_for_a_missing_wapp() {
    let wapps = vec![bill_audit()];
    let (mut opened, open) = open_log();
    assert!(!open_wapp_page(&wapps, "acme.gone", Some("quota-check"), &open, &mut opened));
    assert!(opened.is_empty());
}

#[test]
fn open_refuses_a_disabled_wapp() {
    let wapps = vec![wapp("corp.disabled", "Disabled", false, vec![page("p", "P")])];
    let (mut opened, open) = open_log();
    assert!(!open_wapp_page(&wapps, "corp.disabled", None, &open, &mut opened));
    assert!(!open_wapp_page(&wapps, "corp.disabled", Some("p"), &open, &mut opened));
    assert!(opened.is_empty());
}

#[test]
fn open_refuses_a_wapp_with_no_pages() {
    let wapps = vec![wapp("corp.themes", "Themes", true, Vec::new())];
    let (mut opened, open) = open_log();
    assert!(!open_wapp_page(&wapps, "corp.themes", None, &open, &mut opened));
    assert!(opened.is_empty());
}

#[test]
fn open_refuses_an_unknown_page_id() {
    let wapps = vec![bill_audit()];
    let (mut opened, open) = open_log();
    assert!(!open_wapp_page(&wapps, "acme.bill-audit", Some("nope"), &open, &mut opened));
    assert!(opened.is_empty());
}

#[test]
fn open_resolves_per_wapp_not_globally() {
    let wapps = vec![
        bill_audit(),
        wapp("corp.data-sync", "Data Sync", true, vec![page("quota-check", "Sync Quota")]),
    ];
    let (mut opened, open) = open_log();
    assert!(open_wapp_page(&wapps, "corp.data-sync", Some("quota-check"), &open, &mut opened));
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].key, "corp.data-sync:quota-check");
    assert_eq!(opened[0].title, "Sync Quota");
}


#[test]
fn open_page_payload_defaults_to_no_target() {
    assert_eq!(
        OpenPageEventPayload::default(),
        OpenPageEventPayload { wapp_id: None, page_id: None }
    );
}
