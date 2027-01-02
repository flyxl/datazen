use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::components::connection::object_filter_dialog::{
    ObjectFilterAction, ObjectFilterDialog, ObjectFilterVm,
};
use datazen_ui::i18n::t;
use datazen_ui::views::navigator::navigator_dialogs::{
    build_folder_dialogs, NavigatorDialogsAction, NavigatorDialogsVm,
};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn type_into<S>(rt: &mut Runtime<S>, key: &str, value: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.paste(value);
    rt.frame(0.0);
}

fn assert_inside<S>(rt: &Runtime<S>, size: (f32, f32), label: &str) {
    let (w, h) = size;
    let outside: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| {
            let r = e.rect;
            r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > w + 0.5 || r[1] + r[3] > h + 0.5
        })
        .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
        .collect();
    assert!(outside.is_empty(), "{label}: {} node(s) outside {size:?}: {outside:?}", outside.len());
}


#[derive(Clone)]
struct DialogScene {
    vm: NavigatorDialogsVm,
    actions: Rc<RefCell<Vec<NavigatorDialogsAction>>>,
    filter: ObjectFilterVm,
    filter_actions: Rc<RefCell<Vec<ObjectFilterAction>>>,
    dark: bool,
}

fn dialog_scene(vm: NavigatorDialogsVm, dark: bool) -> DialogScene {
    DialogScene {
        vm,
        actions: Rc::new(RefCell::new(Vec::new())),
        filter: ObjectFilterVm::default(),
        filter_actions: Rc::new(RefCell::new(Vec::new())),
        dark,
    }
}

fn dialog_view(s: &DialogScene, _cx: &mut Cx<DialogScene>) -> El {
    let mut layer = Vec::new();
    let record = |state: &mut DialogScene, action| state.actions.borrow_mut().push(action);
    build_folder_dialogs(
        &s.vm,
        Rc::new(|state: &mut DialogScene| &mut state.vm.new_group_name),
        Rc::new(|state: &mut DialogScene| &mut state.vm.rename_value),
        Rc::new(record),
        Rc::new(move |state: &mut DialogScene, _, action| record(state, action)),
        None,
        None,
        s.dark,
        &mut layer,
    );
    if s.filter.open {
        let _ = ObjectFilterDialog::<DialogScene>::new(&s.filter)
            .on_vm(|state: &mut DialogScene| &mut state.filter)
            .on_action(|state: &mut DialogScene, action| state.filter_actions.borrow_mut().push(action))
            .build(s.dark, &mut layer);
    }
    col().w_full().h_full().children(layer)
}

fn dialog_runtime(scene: DialogScene, size: (f32, f32)) -> Runtime<DialogScene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(scene, dialog_view, size, Env { system_dark: dark, scale: 1.0 });
    rt.frame(0.0);
    rt
}

#[test]
fn new_group_dialog_trims_the_name_and_routes_add_then_close() {
    let vm = NavigatorDialogsVm {
        new_group_open: true,
        ..Default::default()
    };
    let mut rt = dialog_runtime(dialog_scene(vm, true), DESIGN);
    type_into(&mut rt, "navigator-new-group-dialog-input", "  Dev Team  ");
    click(&mut rt, "navigator-new-group-dialog-ok");
    let actions = rt.state.actions.borrow();
    assert!(actions.contains(&NavigatorDialogsAction::AddGroup("Dev Team".to_owned())), "trimmed name added");
    assert!(actions.contains(&NavigatorDialogsAction::CloseNewGroup), "dialog closes after add");
}

#[test]
fn empty_group_name_only_closes_the_dialog() {
    let vm = NavigatorDialogsVm {
        new_group_open: true,
        ..Default::default()
    };
    let mut rt = dialog_runtime(dialog_scene(vm, true), DESIGN);
    click(&mut rt, "navigator-new-group-dialog-ok");
    assert_eq!(
        rt.state.actions.borrow().as_slice(),
        &[NavigatorDialogsAction::CloseNewGroup],
        "empty names never reach AddGroup"
    );
}

#[test]
fn rename_dialog_routes_old_and_trimmed_new_names() {
    let vm = NavigatorDialogsVm {
        renaming_group: Some("Old".to_owned()),
        ..Default::default()
    };
    let mut rt = dialog_runtime(dialog_scene(vm, true), DESIGN);
    assert_eq!(text_of(&rt, "navigator-rename-group-dialog-title"), t("main.ctx.renameGroup"));
    type_into(&mut rt, "navigator-rename-group-dialog-input", "  New  ");
    click(&mut rt, "navigator-rename-group-dialog-ok");
    assert!(rt.state.actions.borrow().contains(&NavigatorDialogsAction::RenameGroup {
        old: "Old".to_owned(),
        new: "New".to_owned(),
    }), "rename carries both names");
}

#[test]
fn object_filter_save_and_close_use_the_actual_component_actions() {
    let mut scene = dialog_scene(NavigatorDialogsVm::default(), true);
    scene.filter.open = true;
    let mut rt = dialog_runtime(scene, DESIGN);
    assert!(has_key(&rt, "object-filter-dialog"), "the saved filter component mounts");
    click(&mut rt, "object-filter-save");
    assert!(rt.state.filter_actions.borrow().iter().any(|a| matches!(a, ObjectFilterAction::Save(_))), "save reaches its callback");
    click(&mut rt, "object-filter-cancel");
    assert!(rt.state.filter_actions.borrow().contains(&ObjectFilterAction::Close), "cancel closes");
}

#[test]
fn closed_dialogs_mount_no_navigator_overlays() {
    let rt = dialog_runtime(dialog_scene(NavigatorDialogsVm::default(), true), DESIGN);
    assert!(!has_key(&rt, "navigator-new-group-dialog"), "new group closed");
    assert!(!has_key(&rt, "navigator-rename-group-dialog"), "rename closed");
    assert!(!has_key(&rt, "object-filter-dialog"), "filter closed");
}


#[test]
fn dialog_surfaces_fit_both_sizes_in_both_themes() {
    for size in [MIN, DESIGN] {
        for dark in [true, false] {
            for vm in [
                NavigatorDialogsVm { new_group_open: true, ..Default::default() },
                NavigatorDialogsVm { renaming_group: Some("Old".to_owned()), ..Default::default() },
            ] {
                let dialogs = dialog_runtime(dialog_scene(vm, dark), size);
                assert_inside(&dialogs, size, &format!("folder dialog {size:?} dark={dark}"));
            }
            let mut scene = dialog_scene(NavigatorDialogsVm::default(), dark);
            scene.filter.open = true;
            let filter = dialog_runtime(scene, size);
            assert_inside(&filter, size, &format!("object filter {size:?} dark={dark}"));
        }
    }
}
