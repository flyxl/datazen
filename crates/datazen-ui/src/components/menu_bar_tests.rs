use super::*;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

#[derive(Default)]
struct Scene {
    open_menu: Option<String>,
    selected: Option<String>,
    open_submenu: Option<String>,
}

fn menu_scene(state: &Scene, _: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let menus = vec![
        MenuBarMenu {
            id: "file".to_owned(),
            label: "File".to_owned(),
            items: vec![
                MenuBarItem::item("new-connection", "New connection".to_owned()),
                MenuBarItem::item("import-connections", "Import connections".to_owned()).children(
                    vec![MenuBarItem::item("import-file", "From file".to_owned())],
                ),
            ],
        },
        MenuBarMenu {
            id: "help".to_owned(),
            label: "Help".to_owned(),
            items: vec![MenuBarItem::item("help-docs", "Documentation".to_owned())],
        },
    ];
    let bar = MenuBar::new(&menus, state.open_menu.as_deref())
        .controlled_submenu(
            state.open_submenu.as_deref(),
            |state: &mut Scene, id, open| {
                state.open_submenu = open.then(|| id.to_owned());
            },
        )
        .on_open(|state: &mut Scene, id| state.open_menu = Some(id.to_owned()))
        .on_hover(|state: &mut Scene, id| state.open_menu = Some(id.to_owned()))
        .on_select_action(|state: &mut Scene, id, _| state.selected = Some(id.to_owned()))
        .on_close(|state: &mut Scene| {
            state.open_menu = None;
            state.open_submenu = None;
        })
        .modal_scope("menu-dismiss-scope")
        .on_navigate(|state: &mut Scene, id, forward| {
            let next = match (id, forward) {
                ("file", _) => "help",
                ("help", _) => "file",
                _ => return,
            };
            state.open_menu = Some(next.to_owned());
        })
        .build(state, false, &mut layer);
    rune_kit::root(
        rune::col()
            .w_full()
            .h_full()
            .child(bar)
            .child(rune::col().key("menu-dismiss-scope").grow(1.0).min_h(0.0)),
        layer,
    )
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).expect(key);
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn focused(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| node.key.as_deref() == Some(key) && node.focused && !node.exiting)
}

#[test]
fn open_menu_switches_on_hover_and_escape_returns_focus_to_trigger() {
    let mut rt = Runtime::new(
        Scene::default(),
        menu_scene,
        (480.0, 320.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);

    let help = rt.find("menu-bar-help-trigger").expect("Help trigger");
    rt.pointer_move(help.0, help.1);
    rt.frame(0.0);
    assert_eq!(
        rt.state.open_menu, None,
        "closed menus do not switch on hover"
    );

    click(&mut rt, "menu-bar-file-trigger");
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));
    let trigger = rt.find("menu-bar-file-trigger").expect("File trigger");
    let menu = rt.find("menu-bar-file-menu").expect("File popup");
    assert!(
        menu.1 > trigger.1,
        "the popup is anchored below its trigger"
    );

    let help = rt.find("menu-bar-help-trigger").expect("Help trigger");
    rt.pointer_move(help.0, help.1);
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("help"));
    assert!(rt.find("menu-bar-help-menu").is_some());

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu, None);
    assert!(focused(&rt, "menu-bar-help-trigger"));
}

#[test]
fn titlebar_menu_groups_and_host_action_routes_match_the_react_menu() {
    let menus = build_menus(MenuBarTheme::System);
    assert_eq!(
        menus
            .iter()
            .map(|menu| menu.id.as_str())
            .collect::<Vec<_>>(),
        ["file", "view", "tools", "help"]
    );
    assert_eq!(
        route_menu_action("theme-light"),
        MenuBarAction::SetTheme(MenuBarTheme::Light)
    );
    assert_eq!(
        route_menu_action("schema-diff"),
        MenuBarAction::OpenSchemaDiff
    );
    assert_eq!(route_menu_action("data-sync"), MenuBarAction::OpenDataSync);
    assert_eq!(
        route_menu_action("data-transfer"),
        MenuBarAction::OpenDataTransfer
    );
    assert_eq!(
        route_menu_action("backup"),
        MenuBarAction::OpenBackup { restore: false }
    );
    assert_eq!(
        route_menu_action("restore"),
        MenuBarAction::OpenBackup { restore: true }
    );
    assert_eq!(route_menu_action("view-logs"), MenuBarAction::OpenLogDir);
    assert_eq!(
        route_menu_action("fullscreen"),
        MenuBarAction::ToggleFullscreen
    );
    assert_eq!(route_menu_action("help-docs"), MenuBarAction::OpenDocs);
    assert_eq!(
        route_menu_action("help-report"),
        MenuBarAction::OpenReportIssue
    );
    assert_eq!(
        route_menu_action("workflow"),
        MenuBarAction::EmitMenuAction("workflow".to_owned())
    );
    assert_eq!(
        route_menu_action("dashboard"),
        MenuBarAction::EmitMenuAction("dashboard".to_owned())
    );
}

#[test]
fn keyboard_opens_closes_switches_and_outside_press_dismisses_menu() {
    let mut rt = Runtime::new(
        Scene::default(),
        menu_scene,
        (480.0, 320.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);

    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(focused(&rt, "menu-bar-file-trigger"));
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu, None);
    assert!(focused(&rt, "menu-bar-file-trigger"));

    rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("help"));

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu, None);
    assert!(focused(&rt, "menu-bar-help-trigger"));

    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));

    rt.pointer_move(460.0, 300.0);
    rt.frame(0.0);
    rt.pointer_down(460.0, 300.0);
    rt.pointer_up(460.0, 300.0);
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu, None);
}

#[test]
fn keyboard_enter_selects_a_menu_item_and_closes_the_menu() {
    let mut rt = Runtime::new(
        Scene::default(),
        menu_scene,
        (480.0, 320.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);

    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));

    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.0);

    assert_eq!(rt.state.selected.as_deref(), Some("new-connection"));
    assert_eq!(rt.state.open_menu, None);
    assert!(focused(&rt, "menu-bar-file-trigger"));
}

#[test]
fn keyboard_closes_import_submenu_one_level_at_a_time() {
    let mut rt = Runtime::new(
        Scene::default(),
        menu_scene,
        (480.0, 320.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    for key in [Key::Tab, Key::Down, Key::Down, Key::Right] {
        rt.key(KeyEvent::from(key));
        rt.frame(0.0);
    }
    assert_eq!(rt.state.open_submenu.as_deref(), Some("import-connections"));
    rt.key(KeyEvent::from(Key::Left));
    rt.frame(0.0);
    assert_eq!(rt.state.open_submenu, None);
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));
    rt.key(KeyEvent::from(Key::Right));
    rt.frame(0.0);
    assert_eq!(rt.state.open_submenu.as_deref(), Some("import-connections"));
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu.as_deref(), Some("file"));
    assert_eq!(rt.state.open_submenu, None);
    assert!(focused(&rt, "menu-bar-file-item1"));
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert_eq!(rt.state.open_menu, None);
    assert_eq!(rt.state.open_submenu, None);
    assert!(focused(&rt, "menu-bar-file-trigger"));
}
