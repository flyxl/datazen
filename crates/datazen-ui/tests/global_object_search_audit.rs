use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::views::navigator::navigator_dialogs::{
    build_folder_dialogs, NavigatorDialogsAction, NavigatorDialogsVm,
};

const DESIGN: (f32, f32) = (1440.0, 816.0);

#[derive(Clone)]
struct DialogScene {
    vm: NavigatorDialogsVm,
    actions: Rc<RefCell<Vec<NavigatorDialogsAction>>>,
}

fn dialog_view(s: &DialogScene, _cx: &mut Cx<DialogScene>) -> El {
    let mut layer = Vec::new();
    let record = |state: &mut DialogScene, action| state.actions.borrow_mut().push(action);
    build_folder_dialogs(
        &s.vm,
        Rc::new(|s: &mut DialogScene| &mut s.vm.new_group_name),
        Rc::new(|s: &mut DialogScene| &mut s.vm.rename_value),
        Rc::new(record),
        Rc::new(move |state: &mut DialogScene, _, action| record(state, action)),
        None,
        None,
        true,
        &mut layer,
    );
    col().w_full().h_full().children(layer)
}

#[test]
fn rename_with_a_valid_name_fires_rename_then_close() {
    let mut vm = NavigatorDialogsVm::default();
    vm.renaming_group = Some("old".to_owned());
    vm.rename_value = rune::TextEdit::new("  new  ".to_owned());
    let scene = DialogScene { vm, actions: Rc::new(RefCell::new(Vec::new())) };
    let mut rt = Runtime::new(scene, dialog_view, DESIGN, Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    let (x, y) = rt.find("navigator-rename-group-dialog-ok").unwrap_or_else(|| panic!("ok laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.actions.borrow().as_slice(),
        &[
            NavigatorDialogsAction::RenameGroup { old: "old".to_owned(), new: "new".to_owned() },
            NavigatorDialogsAction::CloseRename,
        ],
        "a valid rename emits the trimmed new name then closes"
    );
}

#[test]
fn rename_fires_even_when_the_old_name_is_empty() {
    let mut vm = NavigatorDialogsVm::default();
    vm.renaming_group = Some(String::new());
    vm.rename_value = rune::TextEdit::new("  new  ".to_owned());
    let scene = DialogScene { vm, actions: Rc::new(RefCell::new(Vec::new())) };
    let mut rt = Runtime::new(scene, dialog_view, DESIGN, Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    let (x, y) = rt.find("navigator-rename-group-dialog-ok").unwrap_or_else(|| panic!("ok laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.actions.borrow().as_slice(),
        &[
            NavigatorDialogsAction::RenameGroup { old: String::new(), new: "new".to_owned() },
            NavigatorDialogsAction::CloseRename,
        ],
        "React's renamingGroup !== null gate still fires renameGroup for an empty old name"
    );
}
