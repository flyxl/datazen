//! Global work resumption and SQL resources share the live workspace owners.
mod activity;
mod files;
mod library;
pub(crate) use activity::rename_dialog;
pub(crate) use files::poll;
pub(crate) use library::library;

use crate::{
    i18n::t,
    icons::*,
    state_def::AppState,
    types::Section,
    ui::{dialog::focused_enter, field::TextField, kit::kit, theme::colors},
};
use datazen_ui_api::{TabKind, WorkspaceApi};
use rune::{col, icon, row, text, tok::Theme, El, ScrollSpec, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant};
use std::{collections::HashMap, path::PathBuf, rc::Rc};

// A visual link to the navigator, never an inferred production/safety classification.
pub(crate) fn connection_ink(id: &str, dark: bool) -> rune::Color {
    let index = id
        .bytes()
        .fold(0usize, |n, b| n.wrapping_mul(31).wrapping_add(b as usize));
    rune::tok::accent(index, dark)
}

#[derive(Default)]
pub(crate) struct Hub {
    visits: Vec<u32>,
    closed: Vec<activity::Closed>,
    names: HashMap<u32, String>,
    files: HashMap<u32, PathBuf>,
    recent_files: Vec<PathBuf>,
    pub(crate) rename: Option<u32>,
    name: TextEdit,
    search: TextEdit,
    source: library::Source,
    home_list: HomeList,
    pub(crate) error: Option<&'static str>,
    reading: Option<files::Reading>,
    picker: Option<Rc<()>>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum HomeList {
    #[default]
    Recent,
    Open,
    Closed,
}

fn button(
    key: &str,
    label: &str,
    primary: bool,
    dark: bool,
    action: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let control = Button::new(label.to_owned())
        .variant(if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .build(kit(dark))
        .key(key.to_owned())
        .on_press_tx(action.clone());
    focused_enter(control, key.to_owned(), action)
}

fn chip(
    key: &str,
    label: &str,
    active: bool,
    dark: bool,
    action: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let c = colors(dark);
    let control = row()
        .key(key.to_owned())
        .role("tab")
        .focusable(true)
        .focus_selected(active)
        .label(label.to_owned())
        .focus_ring(2., -2., c.accent)
        .h(30.)
        .px(11.)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(if active {
            c.accent.alpha(0.14)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(c.surface_raised)
        .child(
            text(label.to_owned())
                .font(TextStyle::new(12., 600.))
                .color(if active { c.accent } else { c.fg_secondary }),
        )
        .on_press_tx(action.clone());
    focused_enter(control, key.to_owned(), action)
}

fn heading(label: &str, dark: bool) -> El {
    text(label.to_owned())
        .font(TextStyle::new(22., 650.).lh(30.))
        .color(colors(dark).fg)
}

fn hint(label: &str, dark: bool) -> El {
    text(label.to_owned())
        .font(TextStyle::new(13., 400.).lh(20.))
        .color(colors(dark).fg_secondary)
        .wrap()
}

fn list(dark: bool) -> El {
    let c = colors(dark);
    col()
        .w_full()
        .min_w(0.)
        .radius(10.)
        .fill(c.surface_alt)
        .border(1., c.edge)
        .border_layout()
}

fn item(
    key: String,
    glyph: &'static rune::Icon,
    title: String,
    detail: &str,
    dirty: bool,
    dark: bool,
    action: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let c = colors(dark);
    let control = row()
        .key(key.clone())
        .w_full()
        .min_w(0.)
        .h(44.)
        .px(14.)
        .gap(10.)
        .center_y()
        .role("button")
        .focusable(true)
        .focus_ring(2., -2., c.accent)
        .label(title.clone())
        .help(title.clone())
        .hover(c.surface_raised)
        .radius(crate::ui::BUTTON_RADIUS)
        .child(icon(glyph, 16.).color(if dirty { c.warning } else { c.fg_secondary }))
        .child(
            text(title)
                .font(TextStyle::new(13., 500.))
                .color(c.fg)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(
            text(detail.to_owned())
                .font(TextStyle::new(12., 400.))
                .color(if dirty { c.warning } else { c.fg_muted })
                .max_w(240.)
                .truncate(),
        )
        .child(icon(&ICON_CHEVRON_RIGHT, 14.).color(c.fg_muted))
        .on_press_tx(action.clone());
    focused_enter(control, key, action)
}

fn tab_item(state: &AppState, tab: &datazen_ui_api::Tab, dark: bool) -> El {
    let id = tab.id;
    let dirty = state.tab_modified(tab);
    let (glyph, label) = match tab.kind {
        TabKind::Query => (
            &ICON_TERMINAL,
            if dirty { "hub.draft" } else { "hub.query" },
        ),
        TabKind::Table => (&ICON_TABLE, if dirty { "hub.staged" } else { "hub.table" }),
        TabKind::Object => (&ICON_FOLDER, "hub.object"),
    };
    let session = state.query_editor_tabs.tab_session.clone();
    item(
        format!("hub-tab-{id}"),
        glyph,
        state.resource_title(tab),
        t(label),
        dirty,
        dark,
        move |s, _| {
            if !Rc::ptr_eq(&session, &s.query_editor_tabs.tab_session)
                || s.connect_loading.is_some()
                || s.native_kv.is_some()
            {
                return;
            }
            if s.tabs.tabs().iter().any(|t| t.id == id) {
                s.select(Section::Workspace);
                if s.active == Section::Workspace && s.tabs.selected().map(|t| t.id) != Some(id) {
                    s.select_tab(id);
                }
                s.hub.visit(Some(id));
            }
        },
    )
}

fn shell(key: &str, body: El) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .h_full()
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(
            col()
                .w_full()
                .max_w(1060.)
                .self_center()
                .padding(28.)
                .gap(22.)
                .child(body),
        )
}

fn home_activity(state: &AppState, dark: bool) -> El {
    let mut tabs = row().center_y().gap(4.).w_full().child(
        text(t("hub.continue"))
            .font(TextStyle::new(15., 600.))
            .color(colors(dark).fg)
            .grow(1.),
    );
    for (key, label, kind) in [
        ("recent", "hub.recent", HomeList::Recent),
        ("open", "hub.open", HomeList::Open),
        ("closed", "hub.closed", HomeList::Closed),
    ] {
        tabs = tabs.child(chip(
            &format!("home-{key}"),
            t(label),
            state.hub.home_list == kind,
            dark,
            move |s, _| s.hub.home_list = kind,
        ));
    }
    let mut rows = list(dark);
    let mut count = 0;
    if state.hub.home_list == HomeList::Closed {
        for entry in state.hub.closed.iter().filter(|e| state.can_reopen(e)) {
            let id = entry.id;
            let lease = state.query_editor_tabs.tab_session.clone();
            rows = rows.child(item(
                format!("hub-reopen-{id}"),
                &ICON_HISTORY,
                entry.title.clone(),
                t("hub.reopen"),
                false,
                dark,
                move |s, _| {
                    if Rc::ptr_eq(&lease, &s.query_editor_tabs.tab_session) {
                        s.reopen(id)
                    }
                },
            ));
            count += 1;
        }
    } else {
        let entries = match state.hub.home_list {
            HomeList::Open => state.tabs.tabs().iter().collect(),
            _ => state.visited_tabs().into_iter().take(6).collect::<Vec<_>>(),
        };
        for tab in entries {
            rows = rows.child(tab_item(state, tab, dark));
            count += 1;
        }
    }
    if count == 0 {
        rows = rows.padding(16.).child(hint(
            t(if state.hub.home_list == HomeList::Closed {
                "hub.noClosed"
            } else {
                "hub.noOpen"
            }),
            dark,
        ));
    }
    col().gap(10.).w_full().child(tabs).child(rows)
}

pub(crate) fn home(state: &AppState, theme: Theme, dark: bool) -> El {
    use super::connections_home;
    let connections = state.visible_connections();
    if connections.is_empty() && state.tabs.tabs().is_empty() {
        return super::connection_open_view::compose_home(
            state,
            dark,
            connections_home::empty_page(state, theme, dark),
        );
    }
    let mut header = row()
        .center_y()
        .w_full()
        .gap(10.)
        .child(heading(t("hub.home"), dark).grow(1.));
    if state.desktop.supports_global_query_history() {
        header = header.child(button(
            "hub-history",
            t("query.historyTitle"),
            false,
            dark,
            |s, _| s.open_global_query_history(),
        ));
    }
    header = header.child(button(
        "hub-library",
        t("hub.library"),
        false,
        dark,
        |s, _| s.select(Section::SqlLibrary),
    ));
    if state.can_start_sql() {
        header = header.child(button(
            "hub-new-query",
            t("common.newQuery"),
            true,
            dark,
            |s, _| {
                s.start_sql();
            },
        ));
    }
    let mut body = col().gap(22.).w_full().min_w(0.).child(header);
    for notice in connections_home::banners(state, theme, dark) {
        body = body.child(notice);
    }
    if !state.tabs.tabs().is_empty() || state.hub.closed.iter().any(|e| state.can_reopen(e)) {
        body = body.child(home_activity(state, dark));
    }
    if !connections.is_empty() {
        body = body.child(connections_home::cards::build(state, connections, dark));
    }
    super::connection_open_view::compose_home(state, dark, shell("hub-home", body))
}
