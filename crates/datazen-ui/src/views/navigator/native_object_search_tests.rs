use super::*;
use datazen_ui_api::{DatabaseNode, SchemaNode};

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

fn find(state: &AppState, name: &str) -> ObjectSearchResult {
    let vm = GlobalObjectSearchVm {
        open: true,
        index: state.native_object_search.index.clone(),
        query: TextEdit::new(name),
    };
    vm.results()
        .into_iter()
        .find(|result| result.name == name)
        .unwrap()
}

#[test]
fn native_scope_lists_real_tables_and_views_and_omits_ambiguous_names() {
    let mut state = live_state();
    state.open_native_object_search();
    assert!(state.native_object_search_is_current());
    let result = find(&state, "recent");
    assert_eq!(result.object_type, ObjectType::View);
    assert_eq!(result.database.as_deref(), Some("db"));
    assert_eq!(result.schema.as_deref(), Some("a"));
    assert!(state.native_object_search.index.iter().all(|entry| entry
        .relations
        .iter()
        .all(|relation| relation.name != "dupe")));
    assert!(unique_open_target(
        state.desktop_catalog.as_ref().unwrap(),
        &result
    ));
}

#[test]
fn native_scope_rejects_queued_ambiguous_forged_and_stale_callbacks() {
    let mut state = live_state();
    state.open_native_object_search();
    let epoch = state.native_object_search.epoch;
    let result = find(&state, "customers");
    let mut forged = result.clone();
    forged.schema = Some("b".into());
    state.native_object_search_action(epoch, ObjectSearchAction::OpenResult(forged));
    assert!(state.tabs.selected().is_none());

    // A formerly unique row became ambiguous while the callback was queued.
    state.desktop_catalog = Some(catalog(true));
    state.native_object_search_action(epoch, ObjectSearchAction::OpenResult(result.clone()));
    assert!(state.tabs.selected().is_none());

    state.desktop_catalog = Some(catalog(false));
    state.navigator_value_search_session_generation = Some(8);
    state.native_object_search_action(epoch, ObjectSearchAction::OpenResult(result.clone()));
    assert!(state.tabs.selected().is_none());
    assert!(!state.native_object_search_is_current());

    state.open_native_object_search();
    state.native_object_search_action(epoch, ObjectSearchAction::OpenResult(result));
    assert!(state.tabs.selected().is_none());
    assert!(state.native_object_search_is_current());
    state.disconnect();
    assert!(!state.native_object_search_is_available());
    assert!(!state.native_object_search_is_current());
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
