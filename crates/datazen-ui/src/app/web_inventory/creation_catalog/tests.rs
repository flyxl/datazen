use super::*;

fn ports(name: &str, port: Option<u16>) -> BTreeMap<String, Option<u16>> {
    [(name.to_owned(), port)].into()
}

#[test]
fn catalog_only_loads_for_explicit_modal_and_discards_a_closed_or_replaced_request() {
    let mut catalog = CreationCatalog::default();
    assert!(catalog.ports().is_none());
    assert!(!catalog.begin(None));
    assert!(catalog.begin(Some(1)));
    assert!(catalog.status() == Status::Loading);
    assert!(!catalog.begin(Some(1)));
    assert!(!catalog.begin(None));
    assert!(!catalog.finish(1, Ok(ports("stale", Some(1)))));
    assert!(catalog.ports().is_none());
    assert!(catalog.begin(Some(2)));
    assert!(!catalog.finish(1, Ok(ports("stale", Some(1)))));
    assert!(catalog.finish(2, Ok(ports("current", None))));
    assert!(catalog.status() == Status::Ready);
    assert_eq!(catalog.ports(), Some(&ports("current", None)));
    assert!(!catalog.begin(Some(2)));
    assert!(!catalog.begin(None));
    assert!(catalog.ports().is_none());
}

#[test]
fn authorization_or_fetch_failure_clears_the_catalog_and_only_explicit_retry_loads() {
    let mut catalog = CreationCatalog::default();
    assert!(catalog.begin(Some(10)));
    assert!(catalog.finish(10, Ok(ports("old", Some(5432)))));
    assert!(catalog.begin(Some(11)));
    assert!(catalog.ports().is_none());
    assert!(catalog.finish(11, Err("PermissionDenied".into())));
    assert!(catalog.status() == Status::Failed);
    assert!(catalog.ports().is_none());
    assert!(catalog.begin(Some(11)));
    assert!(!catalog.begin(Some(11)));
    assert!(catalog.finish(11, Ok(BTreeMap::new())));
    assert!(catalog.status() == Status::Ready);
    assert_eq!(catalog.ports(), Some(&BTreeMap::new()));
}
