use super::*;
use datazen_ui_api::{Catalog, DatabaseNode, MemoryWorkspace, SchemaNode, WorkspaceApi};
use std::borrow::Cow;

#[test]
fn live_catalog_is_the_same_borrow_even_when_empty() {
    let mut state = AppState::default();
    for catalog in [
        Catalog {
            databases: vec![
                DatabaseNode {
                    name: "one".into(),
                    schemas: vec![SchemaNode {
                        name: "owned".into(),
                        tables: vec!["customers".into(), "notes".into()],
                        views: vec!["summary".into()],
                    }],
                },
                DatabaseNode {
                    name: "other".into(),
                    schemas: vec![],
                },
            ],
        },
        Catalog { databases: vec![] },
    ] {
        state.connection.desktop_catalog = Some(catalog);
        let Cow::Borrowed(result) = state.catalog_view() else {
            panic!("a live catalog must never be cloned or replaced");
        };
        assert!(std::ptr::eq(
            result,
            state.connection.desktop_catalog.as_ref().unwrap()
        ));
    }
}

#[test]
fn missing_live_catalog_preserves_owned_demo_fallback() {
    let mut state = AppState::default();
    state.connection.desktop_catalog = None;
    state.workspace = MemoryWorkspace::new();
    state.workspace.connect("local").unwrap();
    let expected = state.catalog();
    assert!(!expected.databases.is_empty());
    let Cow::Owned(result) = state.catalog_view() else {
        panic!("the demo port returns its own catalog");
    };
    assert_eq!(result, expected);
}
