use super::*;
use rune::{col, Cx, Env, Key, KeyEvent, Mods, Runtime};

fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
    let mut layer = Vec::new();
    mount(state, false, &mut layer);
    col().w_full().h_full().children(layer)
}

fn assert_name_owns_focus(rt: &Runtime<AppState>) {
    let elements = rt.elements();
    let frame = elements
        .iter()
        .find(|node| node.key.as_deref() == Some("dashboard-new-panel-name") && !node.exiting)
        .expect("mounted name field owner");
    let prefix = format!("{}/", frame.path);
    assert!(
        elements.iter().any(|node| {
            node.key.as_deref() == Some("input")
                && node.path.starts_with(&prefix)
                && node.path.ends_with("/value/input")
                && node.focusable
                && node.focused
                && !node.exiting
        }),
        "the bound name input, not its styled wrapper, must own focus"
    );
}

#[test]
fn the_create_branch_focuses_the_name_and_escape_does_not_confirm() {
    let mut state = AppState::default();
    state.active = Section::Workflows;
    let dialog = &mut state.workflow_add_dashboard.dialog;
    dialog.begin_open();
    let epoch = dialog.open_epoch;
    assert!(dialog.deliver_list(
        vec![DashboardOptionVm {
            id: "one".into(),
            name: "Existing".into()
        }],
        epoch,
    ));
    assert_eq!(dialog.selection, "one");
    assert!(!dialog.begin_create_new_at(epoch.wrapping_add(1)));
    assert!(!dialog.creating_new);

    let mut rt = Runtime::new(
        state,
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let (x, y) = rt
        .find("dashboard-target-new")
        .expect("mounted create-new control");
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.workflow_add_dashboard.dialog.creating_new);
    assert_eq!(rt.state.workflow_add_dashboard.dialog.open_epoch, epoch);
    assert_name_owns_focus(&rt);
    rt.paste(" synthetic-name");
    rt.frame(0.0);
    assert!(rt
        .state
        .workflow_add_dashboard
        .dialog
        .new_name
        .text
        .contains("synthetic-name"));

    // No retained run is installed in this fixture. A mistaken confirmation
    // reports a stale-run error and stays open; actual Escape closes cleanly.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    let dialog = &mut rt.state.workflow_add_dashboard.dialog;
    assert!(!dialog.open);
    assert!(dialog.error.is_none());
    assert!(!dialog.begin_create_new_at(epoch));
    assert_eq!(rt.state.active, Section::Workflows);
}

#[test]
fn an_empty_dashboard_inventory_focuses_the_bound_name_without_an_input_click() {
    let mut state = AppState::default();
    state.active = Section::Workflows;
    let dialog = &mut state.workflow_add_dashboard.dialog;
    dialog.begin_open();
    assert!(dialog.deliver_list(Vec::new(), dialog.open_epoch));
    let mut rt = Runtime::new(
        state,
        view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    for _ in 0..8 {
        rt.frame(1.0 / 60.0);
    }
    assert_name_owns_focus(&rt);
    rt.paste(" empty-list-name");
    rt.frame(0.0);
    assert!(rt
        .state
        .workflow_add_dashboard
        .dialog
        .new_name
        .text
        .contains("empty-list-name"));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(!rt.state.workflow_add_dashboard.dialog.open);
    assert!(rt.state.workflow_add_dashboard.dialog.error.is_none());
}
