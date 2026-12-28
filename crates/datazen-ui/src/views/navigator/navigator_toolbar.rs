//! Port of `windows/connection/navigator/NavigatorToolbar.tsx`.
//!
//! React renders a 48pt title row (database label + icon buttons) followed by
//! a search row (input + optional value-search entry). Every callback is a
//! prop; this port keeps that seam with [`NavigatorToolbarHostPort`] and an
//! optional [`QueryEditFn`] accessor for the controlled search input. No fake
//! IPC, timer or thread: a missing callback mounts an inert button exactly as
//! React omits an optional prop's button.
//!
//! ## Keys
//!
//! React `data-testid`s are kept verbatim: `navigator-title-row`,
//! `new-connection-button`, `navigator-refresh`, `connection-search-input` and
//! `navigator-search-values`. The remaining buttons carry Rune observation
//! keys named after their React element (`navigator-export`, `navigator-import`,
//! `navigator-new-group`, `navigator-collapse-all`, `navigator-collapse-sidebar`).
//! React's test also pins that no `global-object-search-toggle` is rendered
//! here — that key belongs to `GlobalObjectSearch`, not this toolbar.
//!
use std::rc::Rc;

use rune::{col, icon, row, text, El, Icon, TextEdit};

use crate::i18n::t;
use crate::icons::{
    ICON_CHEVRONS_DOWN_UP, ICON_DOWNLOAD, ICON_FOLDER_PLUS, ICON_PANEL_LEFT_CLOSE, ICON_PLUS,
    ICON_REFRESH, ICON_SEARCH, ICON_TEXT_SEARCH, ICON_UPLOAD,
};
use crate::ui::field::TextField;

/// React `h-12 min-h-[48px]` on the title row.
#[allow(dead_code)] // geometric contract; remove when the host owns the row.
pub const TITLE_ROW_HEIGHT: f32 = 48.0;
/// Measured from the React search row, including its bottom border.
#[allow(dead_code)] // geometric contract; remove when the host owns the row.
pub const SEARCH_ROW_HEIGHT: f32 = 35.0;

#[allow(dead_code)] // React testid; remove when the host owns the row.
pub const TITLE_ROW_KEY: &str = "navigator-title-row";
#[allow(dead_code)] // React testid; remove when the host owns the button.
pub const NEW_CONNECTION_KEY: &str = "new-connection-button";
#[allow(dead_code)] // React testid; remove when the host owns the button.
pub const REFRESH_KEY: &str = "navigator-refresh";
#[allow(dead_code)] // React testid; remove when the host owns the input.
pub const SEARCH_INPUT_KEY: &str = "connection-search-input";
#[allow(dead_code)] // React testid; remove when the host owns the button.
pub const SEARCH_VALUES_KEY: &str = "navigator-search-values";

/// React's controlled `searchQuery` value.
#[allow(dead_code)] // VM mirror; remove when the navigator host owns the query.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigatorToolbarVm {
    pub search_query: TextEdit,
}

impl NavigatorToolbarVm {
    /// React's `searchQuery` string (trimmed-free, exactly as typed).
    #[allow(dead_code)] // VM helper; remove when the host owns the query.
    pub fn search_text(&self) -> &str {
        &self.search_query.text
    }
}

type Press<S> = Rc<dyn Fn(&mut S) + 'static>;
#[allow(dead_code)] // text accessor; remove when the host owns the query.
pub type QueryEditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;

/// Every React prop callback, kept as an injected host port. `new_connection`,
/// `new_group` and `collapse_all` are required in React (always rendered,
/// inert when unwired here); the rest are optional (mounted only when present).
#[allow(dead_code)] // host port; remove when the navigator host wires the toolbar.
pub struct NavigatorToolbarHostPort<S> {
    pub on_new_connection: Option<Press<S>>,
    pub on_new_group: Option<Press<S>>,
    pub on_collapse_all: Option<Press<S>>,
    pub on_export: Option<Press<S>>,
    pub on_import: Option<Press<S>>,
    pub on_refresh: Option<Press<S>>,
    pub on_collapse_sidebar: Option<Press<S>>,
    pub on_search_values: Option<Rc<dyn Fn(&mut S, &mut rune::Tx)>>,
}

impl<S> Default for NavigatorToolbarHostPort<S> {
    fn default() -> Self {
        Self {
            on_new_connection: None,
            on_new_group: None,
            on_collapse_all: None,
            on_export: None,
            on_import: None,
            on_refresh: None,
            on_collapse_sidebar: None,
            on_search_values: None,
        }
    }
}

/// A 24×24 icon button: React's `h-6 w-6 rounded-md text-fg-muted
/// hover:bg-surface-raised hover:text-fg`.
fn tool_button<S: 'static>(
    key: &str,
    title: &str,
    glyph: &'static Icon,
    press: Option<Press<S>>,
    dark: bool,
) -> El {
    let colors = crate::ui::theme::colors(dark);
    let mut button = row()
        .key(key.to_owned())
        .role("button")
        .label(title.to_owned())
        .help(title.to_owned())
        .focusable(true)
        .size(24.0, 24.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(colors.surface_raised)
        .hover_group()
        .child(
            icon(glyph, 14.0)
                .color(colors.fg_muted)
                .group_color(colors.fg)
                .a11y_hidden(),
        );
    if let Some(press) = press {
        let on_enter = press.clone();
        button = button
            .on_press(move |s: &mut S| press(s))
            .on_key(move |s: &mut S, event, _| {
                if event.key != rune::Key::Enter || event.mods != rune::Mods::default() {
                    return false;
                }
                on_enter(s);
                true
            });
    }
    button
}

/// Build the two React sibling rows into `layer`.
#[allow(dead_code)] // view entry; remove when the navigator host wires it.
pub fn build<S: 'static>(
    vm: &NavigatorToolbarVm,
    host: &NavigatorToolbarHostPort<S>,
    query_edit: Option<QueryEditFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_rows(vm, host, query_edit, dark, layer, false);
}

pub(crate) fn build_mounted<S: 'static>(
    vm: &NavigatorToolbarVm,
    host: &NavigatorToolbarHostPort<S>,
    query_edit: QueryEditFn<S>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_rows(vm, host, Some(query_edit), dark, layer, true);
}

fn build_rows<S: 'static>(
    vm: &NavigatorToolbarVm,
    host: &NavigatorToolbarHostPort<S>,
    query_edit: Option<QueryEditFn<S>>,
    dark: bool,
    layer: &mut Vec<El>,
    mounted: bool,
) {
    let palette = crate::ui::theme::colors(dark);
    let title_key = if mounted {
        "navigator-connections-title"
    } else {
        "navigator-title"
    };
    let search_key = if mounted {
        "navigator-filter-input"
    } else {
        SEARCH_INPUT_KEY
    };
    let button_key = if mounted {
        "navigator-new-connection"
    } else {
        NEW_CONNECTION_KEY
    };

    // ── Title row ────────────────────────────────────────────────────
    let mut buttons = row().key("navigator-toolbar-buttons").gap(2.0).center_y();
    if let Some(press) = host.on_export.clone() {
        buttons = buttons.child(tool_button::<S>(
            "navigator-export",
            t("common.exportConnections"),
            &ICON_UPLOAD,
            Some(press),
            dark,
        ));
    }
    if let Some(press) = host.on_import.clone() {
        buttons = buttons.child(tool_button::<S>(
            "navigator-import",
            t("common.importConnections"),
            &ICON_DOWNLOAD,
            Some(press),
            dark,
        ));
    }
    buttons = buttons.child(tool_button::<S>(
        button_key,
        t("common.newConnection"),
        &ICON_PLUS,
        host.on_new_connection.clone(),
        dark,
    ));
    buttons = buttons.child(tool_button::<S>(
        "navigator-new-group",
        t("common.newGroup"),
        &ICON_FOLDER_PLUS,
        host.on_new_group.clone(),
        dark,
    ));
    buttons = buttons.child(tool_button::<S>(
        "navigator-collapse-all",
        t("connWin.collapseAll"),
        &ICON_CHEVRONS_DOWN_UP,
        host.on_collapse_all.clone(),
        dark,
    ));
    if let Some(press) = host.on_refresh.clone() {
        buttons = buttons.child(tool_button::<S>(
            if mounted { "tree-refresh" } else { REFRESH_KEY },
            t("connWin.refresh"),
            &ICON_REFRESH,
            Some(press),
            dark,
        ));
    }
    if let Some(press) = host.on_collapse_sidebar.clone() {
        buttons = buttons.child(tool_button::<S>(
            "navigator-collapse-sidebar",
            t("connWin.collapseSidebar"),
            &ICON_PANEL_LEFT_CLOSE,
            Some(press),
            dark,
        ));
    }

    let title_row = row()
        .key("navigator-title-row-content")
        .w_full()
        .h(TITLE_ROW_HEIGHT - 1.0)
        .center_y()
        .justify_between()
        .px(8.0)
        .child(
            text(t("nav.databases"))
                .key(title_key)
                .font(rune::TextStyle::new(13.0, 600.0).lh(18.0))
                .color(palette.fg)
                .shrink()
                .truncate(),
        )
        .child(buttons);
    layer.push(
        col()
            .key(TITLE_ROW_KEY)
            .w_full()
            .h(TITLE_ROW_HEIGHT)
            .min_h(TITLE_ROW_HEIGHT)
            .shrink()
            .child(title_row)
            .child(
                row()
                    .key("navigator-title-row-border")
                    .w_full()
                    .h(1.0)
                    .fill(palette.edge)
                    .a11y_hidden(),
            ),
    );

    // ── Search row ───────────────────────────────────────────────────
    let mut field = TextField::new(search_key, &vm.search_query)
        .height(24.0)
        .grow()
        .pad_x(20.0)
        .text_style(rune::TextStyle::new(12.0, 400.0).lh(16.0))
        .placeholder(t("main.searchPlaceholder"));
    if let Some(edit) = query_edit {
        field = field.on_edit(move |s: &mut S| edit(s));
    } else {
        field = field.disabled(true);
    }
    let mut search_row = row()
        .key(if mounted {
            "navigator-connection-search-input"
        } else {
            "navigator-search-row"
        })
        .w_full()
        .h(SEARCH_ROW_HEIGHT)
        .shrink()
        .gap(4.0)
        .center_y()
        .px(8.0)
        .py(4.0)
        .child(
            row()
                .key("navigator-search-input-wrap")
                .w_full()
                .grow(1.0)
                .min_w(0.0)
                .h(24.0)
                .center_y()
                .child(field.build(dark).radius(6.0).border(
                    1.0,
                    if vm.search_query.focused {
                        palette.accent
                    } else {
                        rune::Color::TRANSPARENT
                    },
                ))
                .child(
                    icon(&ICON_SEARCH, 14.0)
                        .key("navigator-search-icon")
                        .absolute(8.0, 5.0)
                        .color(palette.fg_muted)
                        .a11y_hidden(),
                ),
        );
    if let Some(press) = host.on_search_values.clone() {
        let button = tool_button::<S>(
            SEARCH_VALUES_KEY,
            t("valueSearch.toolbarEntry"),
            &ICON_TEXT_SEARCH,
            None,
            dark,
        )
        .on_press_tx({
            let press = press.clone();
            move |state: &mut S, tx: &mut rune::Tx| press(state, tx)
        });
        search_row = search_row.child(crate::ui::dialog::focused_enter(
            button,
            SEARCH_VALUES_KEY.to_owned(),
            move |state: &mut S, tx: &mut rune::Tx| press(state, tx),
        ));
    }
    layer.push(
        search_row.child(
            row()
                .absolute(0.0, SEARCH_ROW_HEIGHT - 1.0)
                .w_full()
                .h(1.0)
                .fill(palette.edge)
                .a11y_hidden(),
        ),
    );
}
