use super::*;
use datazen_ui_api::{ConnectionProfile, DatabaseNode, SchemaNode};

fn catalog(colliding: bool) -> Catalog {
    Catalog {
        databases: vec![DatabaseNode {
            name: "db".into(),
            schemas: vec![
                SchemaNode {
                    name: "a".into(),
                    tables: vec!["customers".into(), "orders".into(), "dupe".into()],
                    views: vec!["recent".into()],
                },
                SchemaNode {
                    name: "b".into(),
                    tables: if colliding {
                        vec!["customers".into()]
                    } else {
                        Vec::new()
                    },
                    views: vec!["dupe".into()],
                },
            ],
        }],
    }
}

fn live_state() -> AppState {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.desktop_connection = Some("live".into());
    state.desktop_catalog = Some(catalog(false));
    state.navigator_value_search_session_generation = Some(7);
    state
}

fn find<'a>(state: &'a AppState, name: &'a str) -> (usize, Relation<'a>) {
    state
        .native_object_search
        .index
        .matches(name)
        .find_map(|(position, relation, _)| (relation.name == name).then_some((position, relation)))
        .unwrap()
}

#[test]
fn native_scope_lists_real_tables_and_views_and_omits_ambiguous_names() {
    let mut state = live_state();
    state.open_native_object_search();
    assert!(state.native_object_search_is_current());
    let (_, result) = find(&state, "recent");
    assert_eq!(result.kind, NativeRelationKind::View);
    assert_eq!(result.database, "db");
    assert_eq!(result.schema, "a");
    assert!(state
        .native_object_search
        .index
        .matches("")
        .all(|(_, relation, _)| relation.name != "dupe"));
    assert!(unique_open_target(
        state.desktop_catalog.as_ref().unwrap(),
        result
    ));
}

#[test]
fn native_scope_rejects_queued_ambiguous_forged_and_stale_callbacks() {
    let mut state = live_state();
    state.open_native_object_search();
    let epoch = state.native_object_search.epoch;
    let owner = Rc::clone(state.native_object_search.scope.as_ref().unwrap());
    let (position, result) = find(&state, "customers");
    // Result identity is now a position in the immutable catalog snapshot.
    // A forged relation fails the exact independently-checked locator, and
    // the callback cannot pass its own database/schema/name DTO at all.
    assert!(!unique_open_target(
        state.desktop_catalog.as_ref().unwrap(),
        Relation {
            schema: "b",
            ..result
        }
    ));
    let forged = Scope {
        connection: "other".into(),
        generation: owner.generation,
    };
    state.open_native_object_search_result(epoch, &forged, position);
    state.open_native_object_search_result(epoch, &owner, usize::MAX);
    assert!(state.tabs.selected().is_none());

    // A formerly unique row became ambiguous while the callback was queued.
    state.desktop_catalog = Some(catalog(true));
    state.open_native_object_search_result(epoch, &owner, position);
    assert!(state.tabs.selected().is_none());

    // A unique name moved to a different schema; still must not open.
    let mut moved = catalog(false);
    moved.databases[0].schemas[0]
        .tables
        .retain(|name| name != "customers");
    moved.databases[0].schemas[1]
        .tables
        .push("customers".into());
    state.desktop_catalog = Some(moved);
    state.open_native_object_search_result(epoch, &owner, position);
    assert!(state.tabs.selected().is_none());

    state.desktop_catalog = Some(catalog(false));
    state.navigator_value_search_session_generation = Some(8);
    state.open_native_object_search_result(epoch, &owner, position);
    assert!(state.tabs.selected().is_none());
    assert!(!state.native_object_search_is_current());

    state.open_native_object_search();
    state.open_native_object_search_result(epoch, &owner, position);
    assert!(state.tabs.selected().is_none());
    assert!(state.native_object_search_is_current());
    state.disconnect();
    assert!(!state.native_object_search_is_available());
    assert!(!state.native_object_search_is_current());
}

fn fixture_profile() -> ConnectionProfile {
    ConnectionProfile {
        id: "live".into(),
        engine: "sqlite".into(),
        name: "Local db".into(),
        host: None,
    }
}

#[test]
fn sorted_native_positions_keep_case_order_kind_first_reason_and_limit() {
    let catalog = Catalog {
        databases: vec![DatabaseNode {
            name: "db".into(),
            schemas: vec![SchemaNode {
                name: "app".into(),
                tables: vec!["Zebra".into(), "Alpha".into(), "case".into(), "CASE".into()],
                views: vec!["alpha_view".into()],
            }],
        }],
    };
    let index = SearchIndex::capture(&catalog, Some(&fixture_profile()));
    let names: Vec<_> = index
        .matches("")
        .map(|(_, relation, _)| relation.name)
        .collect();
    assert_eq!(names, ["Alpha", "case", "CASE", "Zebra", "alpha_view"]);
    for (query, reason) in [
        (" DB ", "name"),
        ("SQLITE", "type"),
        ("app", "schema"),
        ("aLpHa", "object"),
    ] {
        let results: Vec<_> = index.matches(query).collect();
        assert!(!results.is_empty(), "{query}");
        assert!(
            results.iter().all(|(_, _, found)| *found == Some(reason)),
            "{query}"
        );
    }
    assert!(index.matches("not present").next().is_none());
    let mut many = catalog;
    many.databases[0].schemas[0].tables = (0..150).rev().map(|i| format!("table_{i:03}")).collect();
    let index = SearchIndex::capture(&many, None);
    let results: Vec<_> = index
        .matches("TABLE_")
        .map(|(_, relation, _)| relation.name)
        .collect();
    assert_eq!(results.len(), 100);
    assert_eq!(results.first(), Some(&"table_000"));
    assert_eq!(results.last(), Some(&"table_099"));
    let late: Vec<_> = index
        .matches("table_149")
        .map(|(_, relation, _)| relation.name)
        .collect();
    assert_eq!(late, ["table_149"], "cap only applies after real filtering");
}

fn mounted_search_view(state: &AppState, cx: &mut rune::Cx<AppState>) -> El {
    let mut layer = Vec::new();
    mount(state, cx.system_dark(), &mut layer);
    rune::col().w_full().h_full().children(layer)
}

fn mounted_search(mut state: AppState, dark: bool, size: (f32, f32)) -> rune::Runtime<AppState> {
    state.open_native_object_search();
    let mut rt = rune::Runtime::new(
        state,
        mounted_search_view,
        size,
        rune::Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn get_text(rt: &rune::Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some(key) && !node.exiting)
        .and_then(|node| node.text)
        .expect("real text node")
}

#[test]
fn mounted_actual_search_clear_empty_closed_and_no_fake_actions() {
    let mut state = live_state();
    state.desktop_connections = Some(vec![fixture_profile()]);
    let mut rt = mounted_search(state, false, (1440.0, 900.0));
    assert!(rt.find("global-object-search").is_some());
    assert!(rt.find("global-object-search-clear").is_none());
    rt.paste("not present");
    rt.frame(0.0);
    assert_eq!(
        get_text(&rt, "global-object-search-empty"),
        crate::i18n::t("objectSearch.noResults")
    );
    let (x, y) = rt
        .find("global-object-search-clear")
        .expect("clear is a real control");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.native_object_search.query.text.is_empty());
    assert!(rt
        .find("native-object-search-open-637573746f6d657273")
        .is_some());
    assert!(rt.find("native-object-search-open-726563656e74").is_some());
    for action in ["openData", "select", "insert", "update", "ddl"] {
        assert!(rt.find(&format!("object-search-action-{action}")).is_none());
    }
    rt.update(|state, _| state.close_native_object_search());
    rt.frame(0.0);
    assert!(rt.find("global-object-search").is_none());

    let mut state = live_state();
    state.desktop_catalog = Some(Catalog {
        databases: Vec::new(),
    });
    let empty = mounted_search(state, false, (1440.0, 900.0));
    assert_eq!(
        get_text(&empty, "global-object-search-empty"),
        crate::i18n::t("objectSearch.native.empty")
    );
}

#[test]
fn mounted_actual_search_cap_and_geometry_are_preserved() {
    let long = "长".repeat(60) + "/quoted.name";
    let mut state = live_state();
    let mut tables: Vec<_> = (0..150).rev().map(|i| format!("table_{i:03}")).collect();
    tables.push(long.clone());
    state.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "db".into(),
            schemas: vec![SchemaNode {
                name: "app".into(),
                tables,
                views: vec![],
            }],
        }],
    });
    let mut rt = mounted_search(state, false, (1440.0, 900.0));
    let rows = rt
        .elements()
        .iter()
        .filter(|node| {
            !node.exiting
                && node
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("native-object-search-open-"))
        })
        .count();
    assert_eq!(rows, 100, "real mounted rows, not an iterator-only cap");
    rt.paste("TABLE_149");
    rt.frame(0.0);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|node| !node.exiting
                && node
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("native-object-search-open-")))
            .count(),
        1
    );

    for size in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [false, true] {
            let mut state = live_state();
            state.desktop_catalog = Some(Catalog {
                databases: vec![DatabaseNode {
                    name: "db".into(),
                    schemas: vec![SchemaNode {
                        name: "app".repeat(14),
                        tables: vec![long.clone()],
                        views: Vec::new(),
                    }],
                }],
            });
            let mut rt = mounted_search(state, dark, size);
            for query in ["", "no-match-no-match-no-match"] {
                if !query.is_empty() {
                    rt.paste(query);
                    rt.frame(0.0);
                }
                assert!(rt.find("global-object-search").is_some());
                for element in rt.elements() {
                    let [x, y, w, h] = element.visible;
                    assert!(
                        x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
                        "{size:?} dark={dark}: {} {:?}",
                        element.path,
                        element.visible
                    );
                }
            }
        }
    }
}

#[test]
fn native_object_search_autofocus_accepts_text_then_escape_restores_opener() {
    use rune::{col, row, Cx, El, Env, Key, KeyEvent, Mods, Runtime};

    fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
        let mut layer = Vec::new();
        mount(state, false, &mut layer);
        col()
            .w_full()
            .h_full()
            .child(
                row()
                    .key(OPEN_KEY)
                    .size(30.0, 30.0)
                    .focusable(true)
                    .on_press(AppState::open_native_object_search),
            )
            .children(layer)
    }

    fn focused(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|node| node.key.as_deref() == Some(key) && node.focused && !node.exiting)
    }

    let mut rt = Runtime::new(
        live_state(),
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(focused(&rt, OPEN_KEY));
    let (x, y) = rt.find(OPEN_KEY).expect("search opener");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert!(rt.state.native_object_search_is_current());
    let elements = rt.elements();
    let shell = elements
        .iter()
        .find(|node| node.key.as_deref() == Some("global-object-search-input") && !node.exiting)
        .expect("mounted field shell");
    let input_path = format!("{}/value/input", shell.path);
    assert!(
        elements
            .iter()
            .any(|node| node.path == input_path && node.focusable && node.focused && !node.exiting),
        "expected focus in {input_path}, got {:?}",
        elements
            .iter()
            .filter(|node| node.focused && !node.exiting)
            .map(|node| &node.path)
            .collect::<Vec<_>>()
    );
    // No click/tap after opening: normal keyboard focus must already be here.
    rt.paste("recent");
    rt.frame(0.0);
    assert_eq!(rt.state.native_object_search.query.text, "recent");
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(!rt.state.native_object_search_is_current());
    assert!(rt.state.native_object_search.query.text.is_empty());
    assert!(focused(&rt, OPEN_KEY));
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn mounted_object_search_retains_draft_against_titlebar_settings_shortcut() {
    use crate::types::Section;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let mut rt = Runtime::new(
        live_state(),
        crate::app::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.on_key = Some(crate::app::app_key);
    let settle = |rt: &mut Runtime<AppState>| {
        for _ in 0..24 {
            rt.frame(1.0 / 60.0);
        }
    };
    settle(&mut rt);
    let (x, y) = rt.find(OPEN_KEY).expect("real navigator search opener");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.native_object_search_is_current());
    rt.paste("recent");
    settle(&mut rt);
    assert_eq!(rt.state.native_object_search.query.text, "recent");

    let settings = || KeyEvent {
        key: Key::Command(','),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    rt.key(settings());
    settle(&mut rt);
    assert_eq!(rt.state.active, Section::Workspace);
    assert!(rt.state.native_object_search_is_current());
    assert_eq!(rt.state.native_object_search.query.text, "recent");
    assert!(!rt.state.connection_dialog_open && !rt.state.import_dialog_open);

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(!rt.state.native_object_search_is_current());
    rt.key(settings());
    settle(&mut rt);
    assert_eq!(rt.state.active, Section::Settings);
}
