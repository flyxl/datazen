//! Fixtures mount the production read-only object renderer or the real Table
//! DDL workspace. The retired standalone Execute/DDL stage is not simulated.
#![allow(dead_code)]
use datazen_ui::{
    views::database_object_view::{self, ObjectDefinition},
    AppState, TableView,
};
use datazen_ui_api::{native_navigator_objects::SchemaObject, ObjectKind, WorkspaceApi};
use rune::{col, Cx, El, Env, Runtime};

pub const MIN: (f32, f32) = (960.0, 640.0);
pub const DESIGN: (f32, f32) = (1440.0, 816.0);
pub const SQL: &str = "CREATE TRIGGER preserved\nBEGIN SELECT 'definition 雪'; END";

pub struct Scene {
    pub object: SchemaObject,
    pub definition: ObjectDefinition,
    pub refreshes: usize,
}

pub fn scene(kind: ObjectKind, schema: Option<&str>) -> Scene {
    let mut definition = ObjectDefinition::default();
    definition.apply_ddl(Ok(SQL.into()));
    Scene {
        object: SchemaObject {
            kind,
            name: "preserved".into(),
            schema: schema.map(str::to_owned),
            signature: None,
            target_schema: None,
            target_name: None,
        },
        definition,
        refreshes: 0,
    }
}

fn view(s: &Scene, cx: &mut Cx<Scene>) -> El {
    col()
        .w_full()
        .h_full()
        .child(database_object_view::build_read_only(
            &s.object,
            &s.definition,
            |s: &mut Scene| {
                s.refreshes += 1;
                s.definition.begin_load();
            },
            cx.system_dark(),
        ))
}

pub fn object_rt(s: Scene, size: (f32, f32), dark: bool) -> Runtime<Scene> {
    let mut rt = Runtime::new(s, view, size, env(dark));
    rt.frame(0.0);
    rt
}

pub fn table_rt(
    size: (f32, f32),
    dark: bool,
    loading: bool,
    error: Option<&str>,
) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.open_table_tab("customers").unwrap();
    state.set_table_view(TableView::Ddl);
    let structure = state.structures.get_mut("customers").unwrap();
    structure.loading = loading;
    structure.error = error.map(str::to_owned);
    if error.is_some() {
        structure.data = None;
    }
    let mut rt = Runtime::new(state, datazen_ui::view, size, env(dark));
    rt.frame(0.0);
    rt
}

pub fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

pub fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing actual element {key}"))
}
pub fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}
pub fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    element(rt, key).text.unwrap_or_default()
}
pub fn click<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing action {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}
pub fn inside<S>(rt: &Runtime<S>, size: (f32, f32), panel: &str) {
    let nodes: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains(panel))
        .collect();
    assert!(!nodes.is_empty(), "actual panel {panel} must render");
    for node in nodes {
        let [x, y, w, h] = node.visible;
        assert!(
            x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
            "{panel} {:?} outside {size:?}",
            node.visible
        );
    }
}
