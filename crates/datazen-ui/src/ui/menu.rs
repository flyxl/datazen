//! Menu and context-menu wrappers over `rune-kit`.
//!
//! Thin builders that assemble `rune_kit::Menu` and `rune_kit::MenuItem` so
//! callers get DataZen's entry point without reimplementing popup positioning,
//! the keyboard model, or close logic.
//!
//! # Key convention
//! The root `key` is caller-provided and must be unique within a frame. `rune-kit`
//! derives element keys from it (`{key}-menu`, `{key}-trigger`, `{key}-point`,
//! `{key}-item{i}`, `sep{i}`, `label{i}`, submenu surfaces as `{key}-item{i}-sub`,
//! and dismiss scrim `{key}-scrim`). Colliding root keys cause runtime renames
//! (e.g. `*-menu#dupN`) and should be avoided by callers.
//!
//! # Long menus
//! When the menu is taller than the available viewport, `rune-kit`'s anchored/scroll
//! fitting may not fully clamp an `at(...)`-anchored menu to the window bounds in all
//! cases. Callers should split very long menus (more items than fit the visible window)
//! into submenus.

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

type SelectFn<S> = Box<dyn Fn(&mut S) + 'static>;
type SelectTxFn<S> = Box<dyn Fn(&mut S, &mut Tx) + 'static>;
type SubmenuFn<S> = Rc<dyn Fn(&mut S, bool) + 'static>;
type ScrimPointerMoveFn<S> = Rc<dyn Fn(&mut S, PointerEvent, &mut Tx) + 'static>;

/// A menu item or submenu trigger.
pub struct Item<S: 'static> {
    label: String,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    shortcut: Option<String>,
    badge: Option<String>,
    description: Option<String>,
    danger: bool,
    checked: Option<bool>,
    submenu: Option<(Vec<Entry<S>>, bool)>,
    state: Option<State>,
    disabled: bool,
    on_select: Option<SelectTxFn<S>>,
    on_submenu_change: Option<SubmenuFn<S>>,
}

impl<S: 'static> Item<S> {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            lead: None,
            shortcut: None,
            badge: None,
            description: None,
            danger: false,
            checked: None,
            submenu: None,
            state: None,
            disabled: false,
            on_select: None,
            on_submenu_change: None,
        }
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn lead(mut self, lead: El) -> Self {
        self.lead = Some(lead);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Make this item a submenu trigger with nested entries.
    pub fn submenu(mut self, entries: Vec<Entry<S>>, open: bool) -> Self {
        self.submenu = Some((entries, open));
        self
    }

    /// Update this submenu's open state on hover, press or keyboard activation.
    pub fn on_submenu_change(mut self, change: impl Fn(&mut S, bool) + 'static) -> Self {
        self.on_submenu_change = Some(Rc::new(change));
        self
    }

    pub fn state(mut self, state: State) -> Self {
        self.state = Some(state);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_select(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_select_tx(move |s, _| f(s))
    }

    /// A leaf action that also asks the runtime to perform a platform operation.
    pub fn on_select_tx(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }

    fn into_kit(self, key: String, close: Option<Rc<dyn Fn(&mut S)>>) -> rune_kit::MenuItem {
        let Item {
            label,
            icon,
            lead,
            shortcut,
            badge,
            description,
            danger,
            checked,
            submenu,
            state,
            disabled,
            on_select,
            on_submenu_change,
        } = self;

        let is_leaf = submenu.is_none();
        let mut mi = rune_kit::MenuItem::new(label);

        if let Some(icon) = icon {
            mi = mi.icon(icon);
        }
        if let Some(lead) = lead {
            mi = mi.lead(lead);
        }
        if let Some(shortcut) = shortcut {
            mi = mi.shortcut(shortcut);
        }
        if let Some(badge) = badge {
            mi = mi.badge(badge);
        }
        if let Some(description) = description {
            mi = mi.description(description);
        }
        if danger {
            mi = mi.danger(true);
        }
        if let Some(checked) = checked {
            mi = mi.checked(checked);
        }
        if let Some((entries, open)) = submenu {
            let kit_entries = entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| {
                    entry.into_kit(format!("{key}-sub-item{index}"), close.clone())
                })
                .collect();
            mi = mi.submenu(kit_entries, open);
        }
        if let Some(state) = state {
            mi = mi.state(state);
        }
        mi = mi.disabled(disabled);

        if let Some(change) = on_submenu_change.filter(|_| !is_leaf) {
            let change_from_keyboard = change.clone();
            mi = mi.on_submenu(move |s: &mut S, open| change_from_keyboard(s, open));
            let submenu_key = format!("{key}-sub-menu");
            mi = mi.on_select_tx(move |s: &mut S, tx| {
                change(s, true);
                if tx.by_keys() {
                    tx.focus(submenu_key.clone(), true);
                }
            });
        } else if let Some(f) = on_select {
            if is_leaf {
                if let Some(close) = close {
                    mi = mi.on_select_tx(move |s: &mut S, tx| {
                        f(s, tx);
                        close(s);
                    });
                } else {
                    mi = mi.on_select_tx(f);
                }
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

    fn into_kit(self, key: String, close: Option<Rc<dyn Fn(&mut S)>>) -> rune_kit::MenuEntry {
        match self {
            Entry::Item(item) => rune_kit::MenuEntry::item(item.into_kit(key, close)),
            Entry::Separator => rune_kit::MenuEntry::Separator,
            Entry::Label(label) => rune_kit::MenuEntry::Label(label),
        }
    }
}

pub struct Menu<S: 'static> {
    key: String,
    trigger: Option<El>,
    entries: Vec<Entry<S>>,
    open: bool,
    min_width: Option<f32>,
    at: Option<(f32, f32)>,
    placement: Option<Placement>,
    gutter: Option<f32>,
    standard: bool,
    modal_scope: Option<String>,
    on_close: Option<SelectFn<S>>,
    on_scrim_pointer_move: Option<ScrimPointerMoveFn<S>>,
    close_on_select: bool,
    context: bool,
}

impl<S: 'static> Menu<S> {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            trigger: None,
            entries: Vec::new(),
            open: false,
            min_width: None,
            at: None,
            placement: None,
            gutter: None,
            standard: false,
            modal_scope: None,
            on_close: None,
            on_scrim_pointer_move: None,
            close_on_select: true,
            context: false,
        }
    }

    pub fn trigger(mut self, trigger: El) -> Self {
        self.trigger = Some(trigger);
        self
    }

    pub fn item(mut self, item: Item<S>) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// Append items in order. Equivalent to calling `item` repeatedly.
    pub fn items(mut self, items: impl IntoIterator<Item = Item<S>>) -> Self {
        for item in items {
            self.entries.push(Entry::Item(item));
        }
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

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = Some(w);
        self
    }

    /// Anchor the menu at a window point (e.g. a secondary press position).
    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.at = Some((x, y));
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// The gap between the anchor and the panel (the kit's default is 6pt;
    /// a dropdown with React's `mt-1` passes 4pt).
    pub fn gutter(mut self, gutter: f32) -> Self {
        self.gutter = Some(gutter);
        self
    }

    /// Keep the menu's modal input scope inside a specific content host.
    pub fn modal_scope(mut self, host: impl Into<String>) -> Self {
        self.modal_scope = Some(host.into());
        self
    }

    /// The older bordered, raised look (the kit's `appearance="standard"`),
    /// for dropdowns React styles as bordered floating panels. Its default
    /// `min_width` is 128pt; an explicit `min_width` still wins.
    pub fn standard(mut self, standard: bool) -> Self {
        self.standard = standard;
        self
    }

    /// Called when the menu closes via Escape or an outside press, and (by default)
    /// after a leaf item is selected.
    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close = Some(Box::new(f));
        self
    }

    /// Observe pointer movement over an open menu's outside-press scrim.
    /// The menu remains modal; this is useful for allowing sibling triggers
    /// behind the scrim to react to hover without losing outside dismissal.
    pub fn on_scrim_pointer_move(
        mut self,
        f: impl Fn(&mut S, PointerEvent, &mut Tx) + 'static,
    ) -> Self {
        self.on_scrim_pointer_move = Some(Rc::new(f));
        self
    }

    /// When `true` (default), selecting a leaf item runs its `on_select` then the
    /// close callback once. Set to `false` to keep the menu open after selection.
    /// Escape and outside presses still close through `on_close`.
    pub fn close_on_select(mut self, close: bool) -> Self {
        self.close_on_select = close;
        self
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let Menu {
            key,
            trigger,
            entries,
            open,
            min_width,
            at,
            placement,
            gutter,
            standard,
            modal_scope,
            on_close,
            on_scrim_pointer_move,
            close_on_select,
            context,
        } = self;

        let mut hover_targets = Vec::new();
        if open {
            submenu_hover_targets(&key, &entries, &mut hover_targets);
        }
        let close_rc = on_close.map(|f| Rc::new(f) as Rc<dyn Fn(&mut S)>);
        let has_close = close_rc.is_some();
        let close_for_items = if close_on_select {
            close_rc.clone()
        } else {
            None
        };

        let mut menu = if context {
            let point = at.map(|(x, y)| PointerPress { x, y });
            let trigger = trigger.unwrap_or_else(|| rune::row());
            let mut m = rune_kit::context_menu(&key, trigger, point);
            if open && point.is_none() {
                m = m.open(true);
            }
            m
        } else {
            let mut m = rune_kit::Menu::new(&key);
            if let Some(trigger) = trigger {
                m = m.trigger(trigger);
            }
            m = m.open(open);
            if let Some((x, y)) = at {
                m = m.at(x, y);
            }
            m
        };

        // `standard()` resets the kit's default min_width, so it runs before an
        // explicit `min_width` override.
        if standard {
            menu = menu.standard();
        }
        if let Some(w) = min_width {
            menu = menu.min_width(w);
        }
        if let Some(p) = placement {
            menu = menu.placement(p);
        }
        if let Some(g) = gutter {
            menu = menu.gutter(g);
        }
        // Always wire Esc/outside dismissal to the close callback when provided.
        if let Some(close) = close_rc {
            menu = menu.on_close(move |s: &mut S| close(s));
        }

        for (index, entry) in entries.into_iter().enumerate() {
            menu = match entry.into_kit(format!("{key}-item{index}"), close_for_items.clone()) {
                rune_kit::MenuEntry::Item(item) => menu.item(*item),
                rune_kit::MenuEntry::Separator => menu.separator(),
                rune_kit::MenuEntry::Label(label) => menu.group_label(label),
            };
        }

        let layer_start = layer.len();
        let trigger = menu.build(k, layer);
        if open && has_close {
            if let Some(on_pointer_move) = on_scrim_pointer_move {
                if let Some(scrim) = layer.get_mut(layer_start) {
                    let scrim = std::mem::replace(scrim, rune::el());
                    layer[layer_start] =
                        scrim.on_pointer_move_local(move |s: &mut S, event, tx| {
                            on_pointer_move(s, event, tx);
                        });
                }
            }
            if let Some(scope) = modal_scope {
                if let Some(surface) = layer.get_mut(layer_start + 1) {
                    let surface = std::mem::replace(surface, rune::el());
                    layer[layer_start + 1] = surface.modal_scope(scope);
                }
            }
        }
        layer.extend(hover_targets);
        trigger
    }
}

fn submenu_hover_targets<S: 'static>(key: &str, entries: &[Entry<S>], layer: &mut Vec<El>) {
    let items = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| match entry {
            Entry::Item(item) => Some((index, item)),
            _ => None,
        });
    let submenus = Rc::new(
        items
            .clone()
            .filter_map(|(index, item)| {
                item.submenu.as_ref()?;
                Some((index, item.on_submenu_change.clone()?))
            })
            .collect::<Vec<_>>(),
    );
    let bounds = (!submenus.is_empty())
        .then(|| rune::memo::window_layout(&format!("{key}-menu")))
        .flatten();
    for (index, item) in items {
        let item_key = format!("{key}-item{index}");
        if let Some((entries, true)) = &item.submenu {
            submenu_hover_targets(&format!("{item_key}-sub"), entries, layer);
        }
        let Some([left, top, width, height]) = bounds else {
            continue;
        };
        let Some([x, y, w, h]) = rune::memo::window_layout(&item_key) else {
            continue;
        };
        let (x0, y0) = (x.max(left), y.max(top));
        let (x1, y1) = ((x + w).min(left + width), (y + h).min(top + height));
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let active = (!item.disabled && item.state != Some(State::Disabled)).then_some(index);
        let submenus = submenus.clone();
        // Rune Kit owns the menu rows. Observe their visible bounds without taking presses or focus.
        layer.push(
            rune::el()
                .key(format!("{item_key}-hover"))
                .absolute(x0, y0)
                .size(x1 - x0, y1 - y0)
                .a11y_hidden()
                .on_hover_change(move |state: &mut S, inside, tx| {
                    if !inside {
                        tx.live_only();
                        return;
                    }
                    // Close siblings before opening the hovered item, including for hosts with one open id.
                    for (_, change) in submenus.iter().filter(|(i, _)| Some(*i) != active) {
                        change(state, false);
                    }
                    if let Some((_, change)) = submenus.iter().find(|(i, _)| Some(*i) == active) {
                        change(state, true);
                    }
                }),
        );
    }
}

/// A menu opened at a secondary-press position. When `point` is `None` the
/// menu stays closed and only the trigger is mounted.
pub fn context_menu<S: 'static>(
    key: impl Into<String>,
    trigger: El,
    point: Option<PointerPress>,
) -> Menu<S> {
    let mut menu = Menu::new(key).trigger(trigger).open(point.is_some());
    menu.context = true;
    if let Some(p) = point {
        menu = menu.at(p.x, p.y);
    }
    menu
}
