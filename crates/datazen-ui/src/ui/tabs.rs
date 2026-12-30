//! Tabs: tablist/tab strip with roving focus and optional tabpanel.
//!
//! Ported from `packages/ui/src/Tabs.tsx`. Two modes:
//! - **panel mode** (`panel` set): renders bar + tablist + `role="tabpanel"` body.
//! - **bar-only mode** (`panel` absent): tablist is the root (no extra wrapper).
//!
//! Roving tabindex: active tab is the single Tab stop (`focusable(true)`), others
//! are not focusable. Left/Right/Home/End move selection (automatic activation)
//! and invoke `on_change`; the host rebuilds with the new active tab so roving
//! focus follows the active item. Enter/Space activate the focused tab.
//!
//! ## Accessibility
//!
//! Tab selection is exposed with `focus_selected(selected)` on each tab (the active
//! tab reports selected, others unselected) while roving tabindex keeps only the
//! active tab focusable. In panel mode the tabpanel is associated by name via
//! `role("tabpanel")` and a label matching the active tab's accessible label; rune
//! does not currently expose `aria-controls`, so this name-based association is used
//! until upstream provides it.
//!
//! ## Key convention
//!
//! | part        | key                |
//! |-------------|--------------------|
//! | root        | `<key>`            |
//! | tablist     | `<key>-tablist`    |
//! | tab         | `<key>-tab-{id}`   |
//! | panel       | `<key>-panel`      |
//!

use crate::ui::layout::Flexible;
use rune::{col, row, text, Color, El, Key, KeyEvent};
use rune_kit::list_nav::NavStep;
use std::rc::Rc;

/// All horizontal tab strips wrap. Their owners decide how to move focus
/// and which modifiers and activation keys to handle.
pub(crate) fn tab_target(key: &Key, index: usize, len: usize) -> Option<usize> {
    let step = match key {
        Key::Right => NavStep::Down,
        Key::Left => NavStep::Up,
        Key::Home => NavStep::Home,
        Key::End => NavStep::End,
        _ => return None,
    };
    step.target(Some(index), len, true)
}

#[derive(Clone)]
pub struct TabItem {
    pub id: String,
    pub label: String,
    pub aria_label: Option<String>,
}

impl TabItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            aria_label: None,
        }
    }

    crate::ui::setters! {
        pub aria_label: impl Into<String> => Into::into => Some;
    }
}

type OnChange<S> = Rc<dyn Fn(&mut S, String)>;

pub struct Tabs<S: 'static> {
    key: String,
    items: Vec<TabItem>,
    active_id: String,
    panel: Option<El>,
    on_change: Option<OnChange<S>>,
    aria_label: Option<String>,
}

impl<S: 'static> Tabs<S> {
    pub fn new(key: impl Into<String>, items: Vec<TabItem>, active_id: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            items,
            active_id: active_id.into(),
            panel: None,
            on_change: None,
            aria_label: None,
        }
    }

    crate::ui::setters! {
        /// Panel content for the active tab. If omitted, renders bar-only strip.
        pub panel: El => Some;
    }

    pub fn on_change(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    crate::ui::setters! {
        pub aria_label: impl Into<String> => Into::into => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let active_index = self
            .items
            .iter()
            .position(|i| i.id == self.active_id)
            .unwrap_or(0);
        let active_label = self
            .items
            .get(active_index)
            .map(|item| {
                item.aria_label
                    .clone()
                    .unwrap_or_else(|| item.label.clone())
            })
            .unwrap_or_default();
        let panel_key = format!("{}-panel", self.key);

        let items = Rc::new(self.items);

        let mut list = row()
            .key(format!("{}-tablist", self.key))
            .role("tablist")
            .items_center()
            .gap(4.0)
            .min_w(0.0)
            .scroll(rune::ScrollSpec::default());
        if let Some(label) = &self.aria_label {
            list = list.label(label.clone());
        }

        for (index, item) in items.iter().enumerate() {
            let selected = index == active_index;
            let mut tab = row()
                .key(format!("{}-tab-{}", self.key, item.id))
                .role("tab")
                .focusable(selected) // roving tabindex: only active tab is a Tab stop
                .focus_selected(selected)
                .h(28.0)
                .px(10.0)
                .center()
                .radius(k.radius.sm)
                .fill(if selected {
                    k.c.layer_02
                } else {
                    Color::TRANSPARENT
                })
                .hover(if selected { k.c.layer_02 } else { k.c.hover })
                .label(
                    item.aria_label
                        .clone()
                        .unwrap_or_else(|| item.label.clone()),
                )
                .child(
                    text(item.label.clone())
                        .font(if selected {
                            k.ty.text_small_medium
                        } else {
                            k.ty.text_small
                        })
                        .color(if selected {
                            k.c.text_base
                        } else {
                            k.c.text_muted
                        })
                        .a11y_hidden(),
                );

            if selected {
                tab = tab.border(1.0, k.c.border_base);
            }

            if let Some(change) = &self.on_change {
                let id = item.id.clone();
                let press = change.clone();
                let keys = change.clone();
                let options = items.clone();
                tab = tab.on_press(move |s: &mut S| press(s, id.clone())).on_key(
                    move |s: &mut S, event: &KeyEvent, _: &mut rune::Tx| {
                        let target = match &event.key {
                            Key::Enter => index,
                            Key::Text(t) if t == " " => index,
                            key => {
                                let Some(i) = tab_target(key, index, options.len()) else {
                                    return false;
                                };
                                i
                            }
                        };
                        keys(s, options[target].id.clone());
                        true
                    },
                );
            }

            list = list.child(tab);
        }

        if let Some(panel) = self.panel {
            crate::ui::layout::flexible_column(self.key)
                .flex_height()
                .child(
                    row()
                        .w_full()
                        .h(40.0)
                        .px(8.0)
                        .center_y()
                        .fill(k.c.layer_01)
                        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                        .border_layout()
                        .child(list.flex_width()),
                )
                .child(
                    col()
                        .key(panel_key)
                        .role("tabpanel")
                        .label(active_label)
                        .w_full()
                        .flex_height()
                        .min_w(0.0)
                        .child(panel),
                )
        } else {
            // Bar-only: root is the tablist container with required root key.
            crate::ui::layout::flexible_row(self.key).child(list.flex_width())
        }
    }
}
