//! Actual read-only Object Browser renderer: capability tabs, typed identities,
//! immutable row callbacks, DDL display/copy and the existing layout.
use datazen_ui::i18n::t;
use datazen_ui::views::object_browser::{
    self, ObjectBrowserAction, ObjectBrowserActionFn, ObjectBrowserVm, EDITOR_KEY, ITEM_KEY, KINDS,
    LIST_KEY, ROOT_KEY, TAB_PREFIX,
};
use datazen_ui_api::{native_navigator_objects::SchemaObject, ObjectKind};
use rune::{col, Cx, El, Env, Runtime};
use std::rc::Rc;

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

fn object(name: &str, signature: Option<&str>) -> SchemaObject {
    SchemaObject {
        kind: ObjectKind::Function,
        name: name.into(),
        schema: Some("public".into()),
        signature: signature.map(str::to_owned),
        target_schema: None,
        target_name: None,
    }
}

struct Scene {
    vm: ObjectBrowserVm,
    loads: Vec<ObjectKind>,
    opens: Vec<SchemaObject>,
    rows_share_receipt: bool,
    dark: bool,
}

fn scene(vm: ObjectBrowserVm, dark: bool) -> Scene {
    Scene {
        vm,
        loads: Vec::new(),
        opens: Vec::new(),
        rows_share_receipt: false,
        dark,
    }
}

fn listed_vm() -> ObjectBrowserVm {
    let mut vm = ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec());
    vm.apply_load(Ok(vec![
        object("fn_ok", None),
        object("lookup", Some("integer")),
        object("lookup", Some("text")),
    ]));
    vm
}

fn view(scene: &Scene, _cx: &mut Cx<Scene>) -> El {
    let action: ObjectBrowserActionFn<Scene> = Rc::new(|s, action| match action {
        ObjectBrowserAction::Load(kind) => {
            s.loads.push(kind);
            s.vm.begin_load(kind);
        }
        ObjectBrowserAction::OpenObject { objects, position } => {
            let Some(object) = objects.get(position) else {
                return;
            };
            if s.vm.objects.contains(object) {
                s.rows_share_receipt = Rc::ptr_eq(&s.vm.objects, &objects);
                s.opens.push(object.clone());
                s.vm.select_object(object);
                s.vm.apply_ddl(Ok(format!(
                    "-- {}",
                    object.signature.as_deref().unwrap_or("none")
                )));
            }
        }
    });
    col()
        .w_full()
        .h_full()
        .child(object_browser::build(&scene.vm, &action, scene.dark))
}

fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(
        scene,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}
fn has_key(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}
fn text_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}
fn label_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_default()
}
fn click(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn typed_identities_keep_overloads_null_schema_and_trigger_targets_apart() {
    let integer = object("lookup", Some("integer"));
    let text = object("lookup", Some("text"));
    assert_ne!(integer, text);
    assert_eq!(integer, integer.clone());
    let mut absent = integer.clone();
    absent.signature = None;
    let mut empty = absent.clone();
    empty.signature = Some(String::new());
    assert_ne!(absent, empty);
    let mut absent_schema = integer.clone();
    absent_schema.schema = None;
    assert_ne!(absent_schema, integer);
    let mut trigger = integer.clone();
    trigger.kind = ObjectKind::Trigger;
    trigger.target_name = Some("orders".into());
    let mut other = trigger.clone();
    other.target_name = Some("customers".into());
    assert_ne!(trigger, other);
    other = trigger.clone();
    other.target_schema = Some("other".into());
    assert_ne!(trigger, other);
}

#[test]
fn tabs_and_rows_pin_actual_capability_labels_and_real_read_only_keys() {
    let rt = runtime(scene(listed_vm(), true), DESIGN);
    for key in [
        ROOT_KEY,
        "object-browser-aside",
        "object-browser-tabs",
        LIST_KEY,
        "object-browser-detail",
        ITEM_KEY,
        EDITOR_KEY,
        "object-browser-refresh",
    ] {
        assert!(has_key(&rt, key), "{key}");
    }
    for kind in KINDS {
        let key = format!("{TAB_PREFIX}{}", kind.as_str());
        assert!(has_key(&rt, &key));
        assert_eq!(label_of(&rt, &key), object_browser::kind_label(kind));
    }
    assert_eq!(text_of(&rt, "object-browser-count"), "3");
    assert!(!has_key(&rt, "object-browser-empty"));
    for at in 0..3 {
        assert!(has_key(&rt, &format!("{ITEM_KEY}-{at}")));
    }
    assert_eq!(text_of(&rt, "object-browser-item-name-0"), "fn_ok");
    assert_eq!(text_of(&rt, "object-browser-item-schema-0"), "public");
    assert_eq!(text_of(&rt, "object-browser-selection"), t("objects.pick"));
    assert!(
        !has_key(&rt, "object-browser-execute"),
        "actual preview never executes directly"
    );
    let rt = runtime(
        scene(
            ObjectBrowserVm::new(ObjectKind::Trigger, vec![ObjectKind::Trigger]),
            false,
        ),
        MIN,
    );
    assert!(has_key(&rt, "object-browser-trigger"));
    for unsupported in [
        ObjectKind::Function,
        ObjectKind::Procedure,
        ObjectKind::Sequence,
        ObjectKind::Type,
    ] {
        assert!(!has_key(
            &rt,
            &format!("{TAB_PREFIX}{}", unsupported.as_str())
        ));
    }
}

#[test]
fn selection_borrows_original_rows_and_shows_exact_overload_ddl() {
    let mut rt = runtime(scene(listed_vm(), false), DESIGN);
    click(&mut rt, &format!("{ITEM_KEY}-1"));
    assert!(rt.state.rows_share_receipt);
    assert_eq!(
        rt.state.vm.selected.as_ref(),
        Some(&object("lookup", Some("integer")))
    );
    click(&mut rt, &format!("{ITEM_KEY}-2"));
    assert!(rt.state.rows_share_receipt);
    assert_eq!(
        rt.state.vm.selected.as_ref(),
        Some(&object("lookup", Some("text")))
    );
    assert_eq!(
        rt.state.opens,
        [
            object("lookup", Some("integer")),
            object("lookup", Some("text"))
        ]
    );
    assert_eq!(
        text_of(&rt, "object-browser-selection"),
        "function · lookup"
    );
    assert_eq!(text_of(&rt, "db-object-ddl-ddl"), "-- text");
    assert!(
        has_key(&rt, "db-object-ddl-copy"),
        "real read-only copy control stays mounted"
    );
    let (x, y) = rt.find(&format!("{ITEM_KEY}-0")).expect("actual item");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    assert_eq!(
        rt.state.opens.len(),
        2,
        "no unsupported secondary operation"
    );
    assert!(!has_key(&rt, "object-browser-list-menu-menu"));
    assert!(!has_key(&rt, "object-browser-execute"));
}

#[test]
fn kind_tabs_and_refresh_clear_selection_and_request_the_exact_kind() {
    let mut vm = listed_vm();
    vm.select_object(&object("fn_ok", None));
    vm.apply_ddl(Ok("-- selected".into()));
    let mut rt = runtime(scene(vm, false), DESIGN);
    click(&mut rt, "object-browser-procedure");
    assert_eq!(rt.state.loads, [ObjectKind::Procedure]);
    assert_eq!(rt.state.vm.kind, ObjectKind::Procedure);
    assert!(rt.state.vm.selected.is_none());
    assert!(rt.state.vm.ddl.is_empty());
    assert!(rt.state.vm.loading);
    click(&mut rt, "object-browser-refresh");
    assert_eq!(
        rt.state.loads,
        [ObjectKind::Procedure, ObjectKind::Procedure]
    );
}

#[test]
fn empty_loading_and_error_states_pin_their_keys() {
    let rt = runtime(
        scene(
            ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec()),
            true,
        ),
        MIN,
    );
    assert_eq!(
        text_of(&rt, "object-browser-empty-text"),
        t("objects.empty")
    );
    let mut vm = ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec());
    vm.begin_load(ObjectKind::Function);
    let rt = runtime(scene(vm, false), MIN);
    assert_eq!(
        text_of(&rt, "object-browser-loading-text"),
        t("common.loading")
    );
    let mut vm = ObjectBrowserVm::new(ObjectKind::Function, KINDS.to_vec());
    vm.apply_load(Err("boom".into()));
    let rt = runtime(scene(vm, true), MIN);
    assert!(has_key(&rt, "object-browser-error"));
    assert!(!has_key(&rt, "object-browser-empty"));
}

#[test]
fn actual_read_only_layout_stays_inside_both_windows_and_themes() {
    for (width, height) in [MIN, DESIGN] {
        for dark in [false, true] {
            let mut rt = runtime(scene(listed_vm(), dark), (width, height));
            for key in [
                None,
                Some("object-browser-item-1"),
                Some("object-browser-refresh"),
            ] {
                if let Some(key) = key {
                    click(&mut rt, key);
                }
                for element in rt.elements().into_iter().filter(|e| !e.exiting) {
                    let [x, y, w, h] = element.rect;
                    assert!(
                        x >= -0.5 && x + w <= width + 0.5,
                        "{width}x{height} dark={dark}: {:?} {:?}",
                        element.key,
                        element.rect
                    );
                    assert!(
                        y >= -0.5 && y + h <= height + 0.5,
                        "{width}x{height} dark={dark}: {:?} {:?}",
                        element.key,
                        element.rect
                    );
                }
            }
        }
    }
}
