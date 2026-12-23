//! Compact, real disclosures for the existing Query Library views.

use crate::i18n::t;
use crate::icons::{ICON_CLOCK, ICON_CODE_2, ICON_REFRESH, ICON_X};
use crate::query_history_state::QueryLibraryDock;
use crate::state_def::AppState;
use crate::types::QuerySidebarPanel::{self, Favorites, History, Snippets};
use rune::{col, icon, row, text, tok, El, Icon, Key, Mods, Tx};

// Same authored Lucide bookmark as QueryEditorSection's Favorites control.
static BOOKMARK: Icon = Icon {
    name: "query-library-bookmark",
    view: 24.0,
    body: r#"<path stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" stroke-linejoin="round" d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/>"#,
};

pub(super) fn label_key(panel: QuerySidebarPanel) -> &'static str {
    match panel {
        Favorites => "query.favorites",
        History => "query.history",
        Snippets => "query.snippets",
    }
}

fn trigger_key(panel: QuerySidebarPanel) -> &'static str {
    match panel {
        Favorites => "query-library-favorites-toggle",
        History => "query-library-history-toggle",
        Snippets => super::query_snippets_menu::TRIGGER,
    }
}

/// A real close button also remains on the pane when the two saved
/// splitter widths leave little room in the main toolbar.
fn dock(panel: QuerySidebarPanel) -> Option<QueryLibraryDock> {
    match panel {
        Favorites => Some(QueryLibraryDock::Favorites),
        History => Some(QueryLibraryDock::History),
        Snippets => None,
    }
}

pub(super) fn header(
    state: &AppState,
    panel: QuerySidebarPanel,
    dual: bool,
    theme: tok::Theme,
    history_clear: Option<El>,
) -> El {
    let trigger = trigger_key(panel);
    let title = match panel {
        History => t("query.historyTitle"),
        Favorites => t("query.favoritesTitle"),
        Snippets => "Query library",
    };
    let saved_snippets = (panel != Snippets).then(|| {
        let key = match (dual, panel) {
            (true, Favorites) => "query-sidebar-favorites-saved-snippets",
            (true, History) => "query-sidebar-history-saved-snippets",
            _ => "query-sidebar-tab-snippets",
        };
        let label = t(label_key(Snippets));
        let select = |state: &mut AppState, tx: &mut Tx| {
            state.select_query_sidebar(Snippets);
            if state.query_sidebar_shows(Snippets) {
                // The old drawer action replaces the disclosure's header.
                tx.focus("query-library-close", tx.by_keys());
            }
        };
        crate::ui::dialog::focused_enter(
            row()
                .key(key)
                .size(22.0, 22.0)
                .shrink()
                .center()
                .radius(6.0)
                .role("button")
                .label(label)
                .help(label)
                .focusable(true)
                .hover(theme.hover)
                .child(
                    icon(&ICON_CODE_2, 14.0)
                        .color(theme.text_secondary)
                        .a11y_hidden(),
                )
                .on_press_tx(select),
            key.to_owned(),
            select,
        )
    });
    let refresh = (panel == Favorites && super::query_favorite_ui::scoped(state)).then(|| {
        let key = "query-favorites-refresh";
        let label = t("connWin.refresh");
        let press = |s: &mut AppState, _tx: &mut Tx| super::query_favorite_ui::manual_refresh(s);
        let control = row()
            .key(key)
            .size(22.0, 22.0)
            .shrink()
            .center()
            .radius(6.0)
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .disabled(!super::query_favorite_ui::can_refresh(state))
            .hover(theme.hover)
            .child(
                icon(&ICON_REFRESH, 14.0)
                    .color(theme.text_secondary)
                    .a11y_hidden(),
            )
            .on_press_tx(press);
        crate::ui::dialog::focused_enter(control, key.to_owned(), press)
    });
    let close_key = match (dual, panel) {
        (true, Favorites) => "query-library-close-favorites",
        (true, History) => "query-library-close-history",
        _ => "query-library-close",
    };
    let close = move |state: &mut AppState, tx: &mut Tx| {
        if let Some(dock) = dock(panel) {
            state.close_query_library_dock(dock);
        } else {
            state.close_query_sidebar();
        }
        tx.focus(trigger, true);
    };
    row()
        .w_full()
        .center_y()
        .gap(6.0)
        .child(
            text(title.to_owned())
                .font(tok::type_::TITLE)
                .color(theme.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(refresh)
        .children(saved_snippets)
        .children(history_clear)
        .child(crate::ui::dialog::focused_enter(
            row()
                .key(close_key)
                .size(22.0, 22.0)
                .shrink()
                .center()
                .radius(6.0)
                .role("button")
                .label(t("common.close"))
                .help(t("common.close"))
                .focusable(true)
                .hover(theme.hover)
                .child(
                    icon(&ICON_X, 14.0)
                        .color(theme.text_secondary)
                        .a11y_hidden(),
                )
                .on_press_tx(close),
            close_key.to_owned(),
            close,
        ))
}

pub(super) fn controls(state: &AppState, theme: tok::Theme, _dark: bool) -> El {
    let mut group = row()
        .key("query-library-controls")
        .shrink()
        .gap(8.0)
        .center_y();
    for (panel, glyph) in [(History, &ICON_CLOCK), (Favorites, &BOOKMARK)] {
        let active = state.query_sidebar_shows(panel);
        let label = t(label_key(panel));
        let key = trigger_key(panel);
        let toggle = move |state: &mut AppState, _: &mut Tx| {
            let Some(target) = dock(panel) else { return };
            state.toggle_query_library_dock(target);
        };
        let mut button = row()
            .key(key)
            .size(28.0, 28.0)
            .shrink()
            .center()
            .radius(9.0)
            .role("button")
            .label(label)
            .help(label)
            .expanded(active)
            .focusable(true)
            .child(
                icon(glyph, 14.0)
                    .color(if active {
                        theme.text
                    } else {
                        theme.text_secondary
                    })
                    .a11y_hidden(),
            )
            .on_press_tx(toggle);
        button = if active {
            button.fill(theme.control_off)
        } else {
            button.hover(theme.hover)
        };
        group = group.child(crate::ui::dialog::focused_enter(
            button,
            key.to_owned(),
            toggle,
        ));
    }
    group
}

pub(super) fn content_width() -> Option<f32> {
    rune::memo::layout_size("query-tab")
        .map(|[width, _]| width)
        .filter(|width| width.is_finite() && *width > 0.0)
}

/// Keep the same keyed ancestor even when the row starts/stops scrolling:
/// Rune scroll state is tied to the keyed path of the mounted scroll node.
pub(super) fn dock_viewport(content: El, narrow: bool) -> El {
    const KEY: &str = "query-library-viewport";
    let viewport = col().key(KEY).w_full().min_w(0.0).h_full().child(content);
    if !narrow {
        return viewport;
    }
    viewport
        .focusable(true)
        .role("region")
        .label(format!(
            "{} · {}",
            t("query.favoritesTitle"),
            t("query.historyTitle")
        ))
        .scroll_x()
        .on_key(|_: &mut AppState, event, tx| {
            if event.mods != Mods::default() || tx.focused() != Some(KEY) {
                return false;
            }
            match event.key {
                Key::Left | Key::Home => tx.scroll_to_x(KEY, 0.0),
                Key::Right | Key::End => tx.scroll_to_x(KEY, DUAL_CONTENT_MIN as f32),
                _ => return false,
            }
            true
        })
}

// This pass only allocates mounted widths. Do not persist these temporary sizes.
pub(super) const DUAL_EDITOR_MIN: u32 = 280;
const DUAL_GUTTERS: u32 = 2;
pub(super) const DUAL_PANE_MIN: u32 = 160;
const DUAL_PANE_MAX: u32 = 420;
pub(super) const DUAL_CONTENT_MIN: u32 = DUAL_EDITOR_MIN + DUAL_GUTTERS + 2 * DUAL_PANE_MIN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DualWidths {
    pub left: u32,
    pub right: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DualWidthError {
    NonFinite,
    Insufficient { available: f32, minimum: u32 },
}

/// Round the available width down, never the floor up into an overflow. Keep
/// both preferences if possible; otherwise take equal reductions while neither
/// is at its minimum, then take any remaining reduction from the other pane.
/// At an odd shared deficit the left gives up the extra point, deterministically.
pub(super) fn dual_widths(
    content_width: f32,
    left_preferred: u32,
    right_preferred: u32,
) -> Result<DualWidths, DualWidthError> {
    if !content_width.is_finite() {
        return Err(DualWidthError::NonFinite);
    }
    if content_width < DUAL_CONTENT_MIN as f32 {
        return Err(DualWidthError::Insufficient {
            available: content_width,
            minimum: DUAL_CONTENT_MIN,
        });
    }
    let pane_budget = content_width.floor() as u32 - DUAL_EDITOR_MIN - DUAL_GUTTERS;
    let left = left_preferred.clamp(DUAL_PANE_MIN, DUAL_PANE_MAX);
    let right = right_preferred.clamp(DUAL_PANE_MIN, DUAL_PANE_MAX);
    let deficit = (left + right).saturating_sub(pane_budget);
    let left_room = left - DUAL_PANE_MIN;
    let right_room = right - DUAL_PANE_MIN;
    let mut left_cut = deficit.div_ceil(2).min(left_room);
    let right_cut = (deficit - left_cut).min(right_room);
    left_cut += deficit - left_cut - right_cut;
    debug_assert!(left_cut <= left_room && right_cut <= right_room);
    Ok(DualWidths {
        left: left - left_cut,
        right: right - right_cut,
    })
}

#[cfg(test)]
mod dual_width_tests {
    use super::*;

    #[test]
    fn retains_preferred_sizes_when_they_fit() {
        assert_eq!(
            dual_widths(1119., 256, 256),
            Ok(DualWidths {
                left: 256,
                right: 256
            })
        );
        assert_eq!(
            dual_widths(794., 256, 256),
            Ok(DualWidths {
                left: 256,
                right: 256
            })
        );
        assert_eq!(
            dual_widths(1200., u32::MAX, 1),
            Ok(DualWidths {
                left: 420,
                right: 160
            })
        );
    }

    #[test]
    fn shrinks_both_then_respects_the_pane_floor_and_editor_budget() {
        assert_eq!(
            dual_widths(639., 256, 256),
            Ok(DualWidths {
                left: 178,
                right: 179
            })
        );
        assert_eq!(
            dual_widths(639., 160, 420),
            Ok(DualWidths {
                left: 160,
                right: 197
            })
        );
        assert_eq!(
            dual_widths(639., 420, 160),
            Ok(DualWidths {
                left: 197,
                right: 160
            })
        );
        assert_eq!(
            dual_widths(602.875, 420, 420),
            Ok(DualWidths {
                left: 160,
                right: 160
            })
        );
    }

    #[test]
    fn reports_unknown_or_insufficient_width_without_hiding_a_pane() {
        assert_eq!(
            dual_widths(f32::NAN, 256, 256),
            Err(DualWidthError::NonFinite)
        );
        assert_eq!(
            dual_widths(f32::INFINITY, 256, 256),
            Err(DualWidthError::NonFinite)
        );
        assert_eq!(
            dual_widths(601.875, 256, 256),
            Err(DualWidthError::Insufficient {
                available: 601.875,
                minimum: 602
            })
        );
    }
}
