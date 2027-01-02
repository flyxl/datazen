
use std::rc::Rc;

use crate::ui::prelude::*;
use rune_kit::Placement;

use crate::ui::menu::Menu;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuBarTheme {
    #[default]
    System,
    Light,
    Dark,
}

impl MenuBarTheme {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

pub const PRODUCT_FEATURES: &[(&str, bool)] = &[
    ("schemaDiff", true),
    ("dataSync", true),
    ("dataTransfer", true),
];

pub fn product_feature_enabled(key: &str) -> bool {
    PRODUCT_FEATURES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, enabled)| *enabled)
        .unwrap_or(false)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuBarItem {
    pub id: String,
    pub label: String,
    pub shortcut: Option<String>,
    pub checked: Option<bool>,
    pub separator: bool,
    pub children: Vec<MenuBarItem>,
}

impl MenuBarItem {
    pub(crate) fn item(id: &str, label: String) -> Self {
        MenuBarItem {
            id: id.to_owned(),
            label,
            ..Self::default()
        }
    }

    pub(crate) fn separator(id: &str) -> Self {
        MenuBarItem {
            id: id.to_owned(),
            separator: true,
            ..Self::default()
        }
    }

    fn shortcut(mut self, shortcut: &str) -> Self {
        self.shortcut = Some(shortcut.to_owned());
        self
    }

    fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    fn children(mut self, children: Vec<MenuBarItem>) -> Self {
        self.children = children;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuBarMenu {
    pub id: String,
    pub label: String,
    pub items: Vec<MenuBarItem>,
}

pub fn build_menus(theme: MenuBarTheme) -> Vec<MenuBarMenu> {
    let item = |id: &str, label: &str| MenuBarItem::item(id, t(label).to_owned());
    let theme_item = |id: &str, label: &str, mode| {
        MenuBarItem::item(id, format!("{}: {}", t("menu.theme"), t(label))).checked(theme == mode)
    };

    let mut tools = Vec::new();
    for (feature, id, label, separator) in [
        ("schemaDiff", "schema-diff", "common.schemaDiff", "sep-3"),
        ("dataSync", "data-sync", "common.dataSync", "sep-3b"),
        (
            "dataTransfer",
            "data-transfer",
            "common.dataTransfer",
            "sep-3a",
        ),
    ] {
        if product_feature_enabled(feature) {
            tools.push(item(id, label));
            tools.push(MenuBarItem::separator(separator));
        }
    }
    tools.extend([
        item("workflow", "menu.workflow"),
        item("dashboard", "menu.dashboard"),
        MenuBarItem::separator("sep-3b"),
        item("backup", "common.backupDatabase"),
        item("restore", "common.restoreDatabase"),
        MenuBarItem::separator("sep-4"),
        item("view-logs", "common.viewLogs"),
    ]);

    vec![
        MenuBarMenu {
            id: "file".to_owned(),
            label: t("menu.file").to_owned(),
            items: vec![
                item("new-connection", "common.newConnection").shortcut("Ctrl+N"),
                MenuBarItem::separator("sep-f1"),
                item("export-config", "common.exportAppData"),
                item("import-config", "common.importAppData"),
                item("export-connections", "common.exportConnections"),
                item("import-connections", "common.importConnections").children(vec![
                    item("import-connections-dbx", "menu.importFromDbx"),
                    item("import-connections-navicat", "menu.importFromNavicat"),
                    item("import-connections-datagrip", "menu.importFromDataGrip"),
                    item("import-connections-dbeaver", "menu.importFromDBeaver"),
                    item("import-connections-tableplus", "menu.importFromTablePlus"),
                    MenuBarItem::separator("sep-import"),
                    item("import-connections-file", "menu.importFromFile"),
                ]),
                MenuBarItem::separator("sep-f2"),
                item("open-settings", "menu.settings").shortcut("Ctrl+,"),
            ],
        },
        MenuBarMenu {
            id: "view".to_owned(),
            label: t("menu.view").to_owned(),
            items: vec![
                theme_item("theme-light", "menu.themeLight", MenuBarTheme::Light),
                theme_item("theme-dark", "menu.themeDark", MenuBarTheme::Dark),
                theme_item("theme-system", "menu.themeSystem", MenuBarTheme::System),
                MenuBarItem::separator("sep-2"),
                item("fullscreen", "menu.fullscreen"),
            ],
        },
        MenuBarMenu {
            id: "tools".to_owned(),
            label: t("menu.tools").to_owned(),
            items: tools,
        },
        MenuBarMenu {
            id: "help".to_owned(),
            label: t("menu.help").to_owned(),
            items: vec![
                item("help-docs", "menu.documentation"),
                MenuBarItem::separator("sep-h1"),
                item("help-report", "menu.reportIssue"),
            ],
        },
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuBarAction {
    SetTheme(MenuBarTheme),
    OpenSchemaDiff,
    OpenDataSync,
    OpenDataTransfer,
    OpenBackup {
        restore: bool,
    },
    OpenLogDir,
    ToggleFullscreen,
    OpenDocs,
    OpenReportIssue,
    EmitMenuAction(String),
}

pub fn route_menu_action(id: &str) -> MenuBarAction {
    if let Some(theme) = id.strip_prefix("theme-") {
        return match theme {
            "light" => MenuBarAction::SetTheme(MenuBarTheme::Light),
            "dark" => MenuBarAction::SetTheme(MenuBarTheme::Dark),
            _ => MenuBarAction::SetTheme(MenuBarTheme::System),
        };
    }
    match id {
        "schema-diff" => MenuBarAction::OpenSchemaDiff,
        "data-sync" => MenuBarAction::OpenDataSync,
        "data-transfer" => MenuBarAction::OpenDataTransfer,
        "backup" => MenuBarAction::OpenBackup { restore: false },
        "restore" => MenuBarAction::OpenBackup { restore: true },
        "view-logs" => MenuBarAction::OpenLogDir,
        "fullscreen" => MenuBarAction::ToggleFullscreen,
        "help-docs" => MenuBarAction::OpenDocs,
        "help-report" => MenuBarAction::OpenReportIssue,
        _ => MenuBarAction::EmitMenuAction(id.to_owned()),
    }
}

pub fn next_menu_id(menus: &[MenuBarMenu], current: &str, forward: bool) -> Option<String> {
    let index = menus.iter().position(|menu| menu.id == current)?;
    let delta = if forward { 1 } else { menus.len() as isize - 1 };
    let next = (index as isize + delta).rem_euclid(menus.len() as isize) as usize;
    Some(menus[next].id.clone())
}

#[derive(Clone, Debug, Default)]
pub struct MenuBarState {
    pub open_menu: Option<String>,
    pub open_submenu: Option<String>,
}

type ActionFn<S> = Rc<dyn Fn(&mut S)>;
type SelectFn<S> = Rc<dyn Fn(&mut S, &str, &mut Tx)>;
type OpenFn<S> = Rc<dyn Fn(&mut S, &str)>;
type SubmenuFn<S> = Rc<dyn Fn(&mut S, &str, bool)>;
type HoverFn<S> = Rc<dyn Fn(&mut S, &str)>;
type NavigateFn<S> = Rc<dyn Fn(&mut S, &str, bool)>;

pub struct MenuBar<'a, S: 'static> {
    menus: &'a [MenuBarMenu],
    open_menu: Option<&'a str>,
    open_submenu: Option<&'a str>,
    on_submenu: Option<SubmenuFn<S>>,
    on_open: Option<OpenFn<S>>,
    on_select: Option<SelectFn<S>>,
    on_close: Option<ActionFn<S>>,
    on_hover: Option<HoverFn<S>>,
    on_navigate: Option<NavigateFn<S>>,
    modal_scope: Option<String>,
}

impl<'a, S: 'static> MenuBar<'a, S> {
    pub fn new(menus: &'a [MenuBarMenu], open_menu: Option<&'a str>) -> Self {
        MenuBar {
            menus,
            open_menu,
            open_submenu: None,
            on_submenu: None,
            on_open: None,
            on_select: None,
            on_close: None,
            on_hover: None,
            on_navigate: None,
            modal_scope: None,
        }
    }

    crate::ui::callbacks! {
        on_open(&mut S, &str);
        on_close(&mut S);
        on_hover(&mut S, &str);
        on_navigate(&mut S, &str, bool);
    }

    pub fn controlled_submenu(
        mut self,
        current: Option<&'a str>,
        select: impl Fn(&mut S, &str, bool) + 'static,
    ) -> Self {
        self.open_submenu = current;
        self.on_submenu = Some(Rc::new(select));
        self
    }

    pub fn on_select(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_select_action(move |s, _, _| f(s))
    }

    pub fn on_select_action(mut self, f: impl Fn(&mut S, &str, &mut Tx) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }

    crate::ui::setters! {
        pub modal_scope: impl Into<String> => Into::into => Some;
    }

    const TRIGGER_PADDING: f32 = 8.0;
    const TRIGGER_GAP: f32 = 2.0;

    pub(crate) fn trigger_strip_width(menus: &[MenuBarMenu], dark: bool) -> f32 {
        let style = kit(dark).ty.text_xsmall;
        menus
            .iter()
            .map(|entry| {
                rune::text::measure(&entry.label, &[], style, None).0 + 2.0 * Self::TRIGGER_PADDING
            })
            .sum::<f32>()
            + menus.len().saturating_sub(1) as f32 * Self::TRIGGER_GAP
    }

    pub fn build(self, _s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let mut bar = row()
            .role("menubar")
            .key("menu-bar")
            .items_center()
            .gap(Self::TRIGGER_GAP)
            .label(t("menu.appName"));

        for menu in self.menus {
            let open = self.open_menu == Some(menu.id.as_str());
            let key = format!("menu-bar-{}", menu.id);
            let menu_id = menu.id.clone();
            let on_open = self.on_open.clone();
            let on_close = self.on_close.clone();

            let mut button = row()
                .role("menuitem")
                .key(format!("{key}-trigger"))
                .radius(k.radius.sm)
                .px(Self::TRIGGER_PADDING)
                .py(2.0)
                .focusable(true)
                .label(menu.label.clone())
                .expanded(open)
                .hover(k.c.surface_raised)
                .on_press(move |s: &mut S| {
                    if open {
                        if let Some(close) = on_close.clone() {
                            close(s);
                        }
                    } else if let Some(open) = on_open.clone() {
                        open(s, &menu_id);
                    }
                });

            if let Some(hover) = self.on_hover.clone() {
                let any_open = self.open_menu.is_some();
                let menu_id = menu.id.clone();
                button = button.on_hover(move |s: &mut S| {
                    if any_open {
                        hover(s, &menu_id);
                    }
                });
            }

            let navigate = self.on_navigate.clone();
            let on_open = self.on_open.clone();
            let menu_id = menu.id.clone();
            let forwards = next_menu_id(self.menus, &menu_id, true);
            let backwards = next_menu_id(self.menus, &menu_id, false);
            button = button.on_key(move |s: &mut S, ev: &rune::KeyEvent, tx: &mut Tx| {
                match ev.key {
                    rune::Key::Down if !open => {
                        if let Some(on_open) = &on_open {
                            on_open(s, &menu_id);
                            return true;
                        }
                    }
                    rune::Key::Right | rune::Key::Left => {
                        let forward = matches!(ev.key, rune::Key::Right);
                        if let Some(navigate) = &navigate {
                            navigate(s, &menu_id, forward);
                            if let Some(next) = if forward { &forwards } else { &backwards } {
                                tx.focus(format!("menu-bar-{next}-trigger"), true);
                            }
                            return true;
                        }
                    }
                    _ => {}
                }
                false
            });

            let trigger_text = text(menu.label.clone())
                .font(k.ty.text_xsmall)
                .color(if open { k.c.text_base } else { k.c.text_muted });
            button = button.child(trigger_text);
            let button = button.fill(if open {
                k.c.surface_raised
            } else {
                rune::Color::TRANSPARENT
            });

            let mut dropdown = Menu::<S>::new(key)
                .trigger(button)
                .open(open)
                .placement(Placement::BottomStart)
                .gutter(2.0)
                .min_width(200.0);
            if let Some(scope) = &self.modal_scope {
                dropdown = dropdown.modal_scope(scope.clone());
            }
            if let Some(close) = self.on_close.clone() {
                dropdown = dropdown.on_close(move |s: &mut S| close(s));
            }
            for item in &menu.items {
                if item.separator {
                    dropdown = dropdown.separator();
                } else {
                    dropdown = dropdown.item(self.entry(item));
                }
            }
            if open {
                if let Some(hover) = self.on_hover.clone() {
                    let active_id = menu.id.clone();
                    let hover_targets: Vec<String> = self
                        .menus
                        .iter()
                        .filter(|candidate| candidate.id.as_str() != active_id.as_str())
                        .map(|candidate| candidate.id.clone())
                        .collect();
                    dropdown = dropdown.on_scrim_pointer_move(move |_, pointer, tx| {
                        for id in &hover_targets {
                            let id = id.clone();
                            let hover = hover.clone();
                            let x = pointer.window_x;
                            let y = pointer.window_y;
                            tx.read_layout(format!("menu-bar-{id}-trigger"), move |s, rect, _| {
                                if rect.is_some_and(|[left, top, width, height]| {
                                    x >= left && x <= left + width && y >= top && y <= top + height
                                }) {
                                    hover(s, &id);
                                }
                            });
                        }
                    });
                }
            }
            bar = bar.child(dropdown.build(&k, layer));
        }
        bar
    }

    fn entry(&self, item: &MenuBarItem) -> crate::ui::menu::Item<S> {
        let mut entry = crate::ui::menu::Item::<S>::new(item.label.clone());
        if let Some(shortcut) = &item.shortcut {
            entry = entry.shortcut(shortcut.clone());
        }
        if let Some(checked) = item.checked {
            entry = entry.checked(checked);
        }
        if !item.children.is_empty() {
            let children: Vec<crate::ui::menu::Entry<S>> = item
                .children
                .iter()
                .map(|child| self.subentry(child))
                .collect();
            entry = entry.submenu(children, self.open_submenu == Some(item.id.as_str()));
            if let Some(change) = self.on_submenu.clone() {
                let id = item.id.clone();
                entry = entry.on_submenu_change(move |s: &mut S, open| change(s, &id, open));
            }
            return entry;
        }
        if let Some(select) = self.on_select.clone() {
            let id = item.id.clone();
            entry = entry.on_select_tx(move |s: &mut S, tx| select(s, &id, tx));
        }
        entry
    }

    fn subentry(&self, item: &MenuBarItem) -> crate::ui::menu::Entry<S> {
        if item.separator {
            return crate::ui::menu::Entry::Separator;
        }
        let mut entry = crate::ui::menu::Item::<S>::new(item.label.clone());
        if let Some(shortcut) = &item.shortcut {
            entry = entry.shortcut(shortcut.clone());
        }
        if let Some(checked) = item.checked {
            entry = entry.checked(checked);
        }
        if let Some(select) = self.on_select.clone() {
            let id = item.id.clone();
            entry = entry.on_select_tx(move |s: &mut S, tx| select(s, &id, tx));
        }
        crate::ui::menu::Entry::Item(entry)
    }
}

#[cfg(test)]
#[path = "menu_bar_tests.rs"]
mod tests;
