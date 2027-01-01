//! Shared leaves of the mounted query-library Favorites and History docks.
//!
//! The actual workspace owns selection, authorization, search and menus. There
//! is no second stage-only sidebar or action reducer.

use crate::ui::menu::{context_menu, Item};
use crate::ui::prelude::*;
use rune::{Icon, PointerPress};
use rune_kit::{IconButton, IconButtonVariant};
use std::rc::Rc;

pub(crate) mod favorites;
pub(crate) mod history;

const FAVORITES_ROOT_KEY: &str = "favorites-root";
const HISTORY_SEARCH_KEY: &str = "query-history-search";
const SCOPE_CURRENT_KEY: &str = "history-scope-current";
const SCOPE_ALL_KEY: &str = "history-scope-all";
const HISTORY_MENU_KEY: &str = "history-context-menu";

/// React `historyScopeMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryScope {
    #[default]
    Current,
    All,
}

/// A 24pt icon-only control on a panel header.
pub fn icon_button<S: 'static>(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    press: Option<Rc<dyn Fn(&mut S) + 'static>>,
    dark: bool,
) -> El {
    let mut button = IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .label(label.to_owned())
        .build_keyed(kit(dark), key.to_owned());
    if let Some(press) = press {
        button = button.on_press(move |s: &mut S| press(s));
    }
    button
}

/// A trailing separator line, matching React's `border-b border-edge`.
pub fn bottom_border(dark: bool) -> El {
    row()
        .w_full()
        .h(1.0)
        .fill(kit(dark).c.border_base)
        .a11y_hidden()
}

fn menu_trigger(key: &str) -> El {
    rune::el()
        .key(format!("{key}-trigger"))
        .size(0.0, 0.0)
        .a11y_hidden()
}

pub(crate) fn history_row_menu<S: 'static>(
    press: PointerPress,
    can_apply: bool,
    apply: impl Fn(&mut S, &mut rune::Tx) + 'static,
    copy: impl Fn(&mut S, &mut rune::Tx) + 'static,
    close: impl Fn(&mut S) + 'static,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let _ = context_menu::<S>(
        HISTORY_MENU_KEY,
        menu_trigger(HISTORY_MENU_KEY),
        Some(press),
    )
    .min_width(180.0)
    .item(
        Item::new(t("query.applySql"))
            .disabled(!can_apply)
            .on_select_tx(apply),
    )
    .item(Item::new(t("common.copySql")).on_select_tx(copy))
    .on_close(close)
    .build(kit(dark), layer);
}
