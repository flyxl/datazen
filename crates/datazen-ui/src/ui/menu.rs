
use std::rc::Rc;

use rune::{El, Icon, PointerEvent, PointerPress, Tx};
use rune_kit::Kit;

pub use rune_kit::Placement;
pub use rune_kit::State;

pub enum Entry<S: 'static> {
    Item(Item<S>),
    Separator,
    Label(String),
}

type SelectFn<S> = Rc<dyn Fn(&mut S)>;
type SelectTxFn<S> = Box<dyn Fn(&mut S, &mut Tx) + 'static>;
type SubmenuFn<S> = Rc<dyn Fn(&mut S, bool) + 'static>;
type ScrimPointerMoveFn<S> = Rc<dyn Fn(&mut S, PointerEvent, &mut Tx) + 'static>;

pub struct Item<S: 'static> {
    inner: rune_kit::MenuItem,
    submenu: Option<(Vec<Entry<S>>, bool)>,
    disabled: bool,
    on_select: Option<SelectTxFn<S>>,
    on_submenu_change: Option<SubmenuFn<S>>,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            inner: rune_kit::MenuItem::new(label),
            submenu: None,
            disabled: false,
            on_select: None,
            on_submenu_change: None,
        }
    }

    crate::ui::kit_methods! {
        pub icon: &'static Icon;
        pub lead: El;
        pub checked: bool;
        pub state: State;
        pub shortcut: impl Into<String>;
        pub badge: impl Into<String>;
        pub description: impl Into<String>;
        pub danger: bool;
    }

    crate::ui::setters! { pub disabled: bool; }

    pub fn submenu(mut self, entries: Vec<Entry<S>>, open: bool) -> Self {
        self.submenu = Some((entries, open));
        self
    }

    crate::ui::callbacks! {
        on_submenu_change(&mut S, bool);
    }

    pub fn on_select(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_select_tx(move |s, _| f(s))
    }

    pub fn on_select_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }

    fn into_kit(self, key: String, close: Option<SelectFn<S>>) -> rune_kit::MenuItem {
        let is_leaf = self.submenu.is_none();
        let mut mi = self.inner.disabled(self.disabled);
        if let Some((entries, open)) = self.submenu {
            let kit_entries = entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| {
                    entry.into_kit(format!("{key}-sub-item{index}"), close.clone())
                })
                .collect();
            mi = mi.submenu(kit_entries, open);
        }
        if let Some(change) = self.on_submenu_change.filter(|_| !is_leaf) {
            let change_from_keyboard = change.clone();
            mi = mi.on_submenu(move |s: &mut S, open| change_from_keyboard(s, open));
            let submenu_key = format!("{key}-sub-menu");
            mi = mi.on_select_tx(move |s: &mut S, tx| {
                change(s, true);
                if tx.by_keys() {
                    tx.focus(submenu_key.clone(), true);
                }
            });
        } else if let Some(f) = self.on_select {
            if let Some(close) = close.filter(|_| is_leaf) {
                mi = mi.on_select_tx(move |s: &mut S, tx| {
                    f(s, tx);
                    close(s);
                });
            } else {
                mi = mi.on_select_tx(f);
            }
        }
        mi
    }
}

impl<S: 'static> Entry<S> {
    pub fn item(item: Item<S>) -> Self {
        Entry::Item(item)
    }

    pub fn separator() -> Self {
        Entry::Separator
    }

    pub fn group_label(label: impl Into<String>) -> Self {
        Entry::Label(label.into())
    }

    fn into_kit(self, key: String, close: Option<SelectFn<S>>) -> rune_kit::MenuEntry {
        match self {
            Entry::Item(item) => rune_kit::MenuEntry::item(item.into_kit(key, close)),
            Entry::Separator => rune_kit::MenuEntry::Separator,
            Entry::Label(label) => rune_kit::MenuEntry::Label(label),
        }
    }
}

pub struct Menu<S: 'static> {
    key: String,
    inner: rune_kit::Menu,
    entries: Vec<Entry<S>>,
    open: bool,
    min_width: Option<f32>,
    at: Option<(f32, f32)>,
    standard: bool,
    modal_scope: Option<String>,
    on_close: Option<SelectFn<S>>,
    on_scrim_pointer_move: Option<ScrimPointerMoveFn<S>>,
    close_on_select: bool,
    context: bool,
}

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>) -> Self {
        let key = key.into();
        Self::from_kit(rune_kit::Menu::new(&key), key, false)
    }

    fn from_kit(inner: rune_kit::Menu, key: String, context: bool) -> Self {
        Self {
            key,
            inner,
            entries: Vec::new(),
            open: false,
            min_width: None,
            at: None,
            standard: false,
            modal_scope: None,
            on_close: None,
            on_scrim_pointer_move: None,
            close_on_select: true,
            context,
        }
    }

    crate::ui::kit_methods! {
        pub trigger: El;
        pub placement: Placement;
        pub gutter: f32;
    }

    crate::ui::setters! { pub min_width: f32 => Some; }

    pub fn item(mut self, item: Item<S>) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = Item<S>>) -> Self {
        self.entries.extend(items.into_iter().map(Entry::Item));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    pub fn group_label(mut self, label: impl Into<String>) -> Self {
        self.entries.push(Entry::Label(label.into()));
        self
    }

    crate::ui::setters! {
        pub open: bool;
        pub standard: bool;
        pub close_on_select: bool;
    }

    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.at = Some((x, y));
        self
    }

    crate::ui::setters! {
        pub modal_scope: impl Into<String> => Into::into => Some;
    }

    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    crate::ui::callbacks! {
        on_scrim_pointer_move(&mut S, PointerEvent, &mut Tx);
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let has_close = self.on_close.is_some();
        let close_for_items = self.on_close.clone().filter(|_| self.close_on_select);
        let mut menu = self
            .inner
            .open(self.open || (self.context && self.at.is_some()));
        if let Some((x, y)) = self.at {
            menu = menu.at(x, y);
        }

        if self.standard {
            menu = menu.standard();
        }
        if let Some(w) = self.min_width {
            menu = menu.min_width(w);
        }
        if let Some(close) = self.on_close {
            menu = menu.on_close(move |s: &mut S| close(s));
        }

        for (index, entry) in self.entries.into_iter().enumerate() {
            menu = match entry
                .into_kit(format!("{}-item{index}", self.key), close_for_items.clone())
            {
                rune_kit::MenuEntry::Item(item) => menu.item(*item),
                rune_kit::MenuEntry::Custom(row) => menu.custom(row),
                rune_kit::MenuEntry::Separator => menu.separator(),
                rune_kit::MenuEntry::Label(label) => menu.group_label(label),
            };
        }

        let layer_start = layer.len();
        let trigger = menu.build(k, layer);
        if self.open && has_close {
            if let Some(on_pointer_move) = self.on_scrim_pointer_move {
                if let Some(scrim) = layer.get_mut(layer_start) {
                    let scrim = std::mem::replace(scrim, rune::el());
                    layer[layer_start] =
                        scrim.on_pointer_move_local(move |s: &mut S, event, tx| {
                            on_pointer_move(s, event, tx);
                        });
                }
            }
            if let Some(scope) = self.modal_scope {
                if let Some(surface) = layer.get_mut(layer_start + 1) {
                    let surface = std::mem::replace(surface, rune::el());
                    layer[layer_start + 1] = surface.modal_scope(scope);
                }
            }
        }
        trigger
    }
}

pub fn context_menu<S: 'static>(
    key: impl Into<String>,
    trigger: El,
    point: Option<PointerPress>,
) -> Menu<S> {
    let key = key.into();
    let inner = rune_kit::context_menu(&key, trigger, None);
    let mut menu = Menu::from_kit(inner, key, true).open(point.is_some());
    if let Some(p) = point {
        menu = menu.at(p.x, p.y);
    }
    menu
}
