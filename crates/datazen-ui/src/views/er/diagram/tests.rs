use super::*;
use datazen_ui_api::{DatabaseNode, SchemaNode};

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
        state.desktop_catalog = Some(catalog);
        let Cow::Borrowed(result) = diagram_catalog(&state) else {
            panic!("a live catalog must never be cloned or replaced");
        };
        assert!(std::ptr::eq(
            result,
            state.desktop_catalog.as_ref().unwrap()
        ));
    }
}

#[test]
fn missing_live_catalog_preserves_owned_demo_fallback() {
    let mut state = AppState::default();
    state.desktop_catalog = None;
    let expected = state.catalog();
    let Cow::Owned(result) = diagram_catalog(&state) else {
        panic!("the demo port returns its own catalog");
    };
    assert_eq!(result, expected);
}
