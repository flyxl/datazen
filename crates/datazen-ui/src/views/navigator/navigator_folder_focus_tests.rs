use super::*;
use rune::{col, row, Cx, Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct Scene {
    vm: NavigatorDialogsVm,
    rename: bool,
    actions: Vec<NavigatorDialogsAction>,
}

fn view(s: &Scene, _: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let record = |s: &mut Scene, action| {
        match action {
            NavigatorDialogsAction::CloseNewGroup => s.vm.new_group_open = false,
            NavigatorDialogsAction::CloseRename => s.vm.renaming_group = None,
            _ => {}
        }
        s.actions.push(action);
    };
    build_folder_dialogs(
        &s.vm,
        Rc::new(|s: &mut Scene| &mut s.vm.new_group_name),
        Rc::new(|s: &mut Scene| &mut s.vm.rename_value),
        Rc::new(record),
        Rc::new(move |s: &mut Scene, _, action| record(s, action)),
        None,
        None,
        false,
        &mut layer,
    );
    col()
        .w_full()
        .h_full()
        .child(
            row()
                .key("folder-focus-opener")
                .size(30.0, 30.0)
                .focusable(true)
                .on_press(|s: &mut Scene| {
                    s.vm.begin_native_folder(s.rename.then(|| "Previous folder".to_owned()));
                }),
        )
        .children(layer)
}

fn focused(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| node.key.as_deref() == Some(key) && node.focused && !node.exiting)
}

fn press(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).expect("visible control");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn native_folder_dialog_names_focus_and_dismiss_without_emitting_writes() {
    for rename in [false, true] {
        let mut rt = Runtime::new(
            Scene {
                rename,
                ..Scene::default()
            },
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
        assert!(focused(&rt, "folder-focus-opener"));
        press(&mut rt, "folder-focus-opener");

        let dialog = if rename { RENAME_GROUP } else { NEW_GROUP };
        let field_key = format!("{dialog}-input");
        let elements = rt.elements();
        let shell = elements
            .iter()
            .find(|node| node.key.as_deref() == Some(field_key.as_str()) && !node.exiting)
            .expect("mounted field shell");
        let input_path = format!("{}/value/input", shell.path);
        assert!(
            elements.iter().any(|node| node.path == input_path
                && node.focusable
                && node.focused
                && !node.exiting),
            "expected focus in {input_path}, got {:?}",
            elements
                .iter()
                .filter(|node| node.focused && !node.exiting)
                .map(|node| &node.path)
                .collect::<Vec<_>>()
        );
        rt.paste("Temporary draft");
        rt.frame(0.0);
        let draft = if rename {
            &rt.state.vm.rename_value
        } else {
            &rt.state.vm.new_group_name
        };
        assert_eq!(
            draft.text,
            if rename {
                "Previous folderTemporary draft"
            } else {
                "Temporary draft"
            }
        );
        assert!(rt.state.actions.is_empty());

        if rename {
            press(&mut rt, &format!("{dialog}-cancel"));
        } else {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.frame(0.0);
        }
        let expected = if rename {
            NavigatorDialogsAction::CloseRename
        } else {
            NavigatorDialogsAction::CloseNewGroup
        };
        assert_eq!(rt.state.actions, [expected]);
        assert!(focused(&rt, "folder-focus-opener"));
    }
}
