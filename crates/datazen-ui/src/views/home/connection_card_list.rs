//! Port of `packages/frontend/src/windows/connection/home/ConnectionCardList.tsx`.
//!
//! React owns the filter text and the expanded flag; Rune keeps them in this
//! view's VM and reports every change through [`ConnectionCardListHostPort`].
//! Connect / new / import are host requests — no IPC, store or async here.
//!
//! Keys match both surfaces the existing home tests pin: Rune's press targets
//! (`connection-{id}`, `conn-open-{id}`, `connections-*`) and the React markers
//! (`home-conn-card-{id}`, `home-conn-connect-{id}`, `home-connections-*`).
//!
//! The host adapter in `views/connections_home/cards.rs` feeds this component
//! from `AppState` and binds the existing connection actions.

use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{col, icon, row, text, El, TextEdit};
use rune_kit::{headless::Button as HeadlessButton, Button, ButtonVariant, ControlSize};

use crate::components::db_type_badge::driver_badge;
use crate::i18n::t;
use crate::icons::{ICON_ARROW_RIGHT, ICON_DOWNLOAD, ICON_LOADER2, ICON_PLUS, ICON_SEARCH, ICON_X};
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::views::engine_label;

/// React `COLLAPSED_COUNT`.
pub const COLLAPSED_COUNT: usize = 6;

/// React `ConnectionEntry['status']` subset this view reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardConnectionStatus {
    #[default]
    Offline,
    Connecting,
    Connected,
}

/// The `ConnectionConfig` fields the card renders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionCardVm {
    pub id: String,
    pub name: String,
    pub engine: String,
    pub host: Option<String>,
    pub port: Option<String>,
    pub database: Option<String>,
    pub group: Option<String>,
    pub pinned: bool,
    /// ISO timestamp; sorting only needs its lexicographic order.
    pub last_connected_at: Option<String>,
}

/// React `ConnectionCardListProps` as a host-owned snapshot.
#[derive(Clone, Debug, Default)]
pub struct ConnectionCardListVm {
    pub connections: Vec<ConnectionCardVm>,
    pub active: BTreeMap<String, CardConnectionStatus>,
    pub filter: TextEdit,
    pub expanded: bool,
    pub can_import: bool,
    pub loading: bool,
}

/// Host requests behind the three actions and the filter/paging state.
pub struct ConnectionCardListHostPort<S> {
    pub on_connect: Option<Rc<dyn Fn(&mut S, String) + 'static>>,
    pub on_new_connection: Option<Rc<dyn Fn(&mut S) + 'static>>,
    pub on_import: Option<Rc<dyn Fn(&mut S) + 'static>>,
    pub on_filter: Option<Rc<dyn Fn(&mut S, String) + 'static>>,
    pub on_expand: Option<Rc<dyn Fn(&mut S, bool) + 'static>>,
    /// Accessor for the host-owned filter text so keystrokes route back into
    /// the caller's state slice.
    pub filter_edit: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>>,
}

impl<S> Default for ConnectionCardListHostPort<S> {
    fn default() -> Self {
        Self {
            on_connect: None,
            on_new_connection: None,
            on_import: None,
            on_filter: None,
            on_expand: None,
            filter_edit: None,
        }
    }
}

/// Filter before sorting. Borrow card data until a caller needs owned cards.
fn matching<'a>(
    connections: &'a [ConnectionCardVm],
    needle: &str,
) -> impl Iterator<Item = &'a ConnectionCardVm> {
    let normalized = needle.trim().to_lowercase();
    connections.iter().filter(move |conn| {
        normalized.is_empty()
            || [
                conn.name.as_str(),
                conn.host.as_deref().unwrap_or(""),
                conn.database.as_deref().unwrap_or(""),
                conn.group.as_deref().unwrap_or(""),
                conn.engine.as_str(),
            ]
            .join(" ")
            .to_lowercase()
            .contains(&normalized)
    })
}

fn ordered<'a>(connections: &'a [ConnectionCardVm], needle: &str) -> Vec<&'a ConnectionCardVm> {
    let mut rows: Vec<_> = matching(connections, needle).collect();
    rows.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.last_connected_at.cmp(&a.last_connected_at))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

pub fn sorted_connections(connections: &[ConnectionCardVm]) -> Vec<ConnectionCardVm> {
    ordered(connections, "").into_iter().cloned().collect()
}

pub fn filtered_connections(
    connections: &[ConnectionCardVm],
    needle: &str,
) -> Vec<ConnectionCardVm> {
    matching(connections, needle).cloned().collect()
}

/// React's `hostPort` fallback chain.
pub fn host_port_label(conn: &ConnectionCardVm) -> String {
    match conn.host.as_deref() {
        Some(host) if !host.is_empty() => match conn.port.as_deref() {
            Some(port) if !port.is_empty() => format!("{host}:{port}"),
            _ => host.to_owned(),
        },
        _ => conn
            .database
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| conn.engine.clone()),
    }
}

fn card<S: 'static>(
    conn: &ConnectionCardVm,
    status: CardConnectionStatus,
    dark: bool,
    host: &ConnectionCardListHostPort<S>,
) -> El {
    let k = kit(dark);
    let base = host_port_label(conn);
    let engine = engine_label(&conn.engine);
    let show_engine = base != engine;
    let meta = {
        match conn.group.as_deref() {
            Some(group) if !group.is_empty() => format!("{base} · {group}"),
            _ => base,
        }
    };
    let row_el = row()
        .key(format!("connection-{}", conn.id))
        .child(
            row()
                .key(format!("home-conn-card-{}", conn.id))
                .a11y_hidden(),
        )
        .w_full()
        .radius(crate::ui::BUTTON_RADIUS)
        .border(1., k.c.border_base)
        .fill(k.c.surface_base)
        .focus_ring(2., -2., k.c.border_focus)
        .hover_border(k.c.border_hover)
        .hover(k.c.surface_raised)
        .hover_group_pointer()
        .cursor(rune::Cursor::Pointer)
        .h(60.0)
        .px(14.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .child(driver_badge(
            &conn.engine,
            format!("conn-chip-{}", conn.id),
            30.0,
            dark,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .key(format!("conn-name-row-{}", conn.id))
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(conn.name.clone())
                                .font(k.ty.text_small)
                                .group_color(k.c.text_accent)
                                .color(k.c.text_base)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .children(
                            show_engine
                                .then(|| text(engine).font(k.ty.text_xsmall).color(k.c.text_muted)),
                        ),
                )
                .child(
                    text(meta.clone())
                        .truncate()
                        .key(format!("conn-meta-{}", conn.id))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                ),
        )
        .child(if status == CardConnectionStatus::Connecting {
            row()
                .key(format!("conn-connecting-{}", conn.id))
                .label(t("conn.connecting"))
                .child(icon(&ICON_LOADER2, 14.).color(k.c.text_muted))
        } else {
            row()
                .key(format!("conn-open-{}", conn.id))
                .child(
                    row()
                        .key(format!("home-conn-connect-{}", conn.id))
                        .a11y_hidden(),
                )
                .child(
                    icon(&ICON_ARROW_RIGHT, 16.)
                        .color(k.c.text_muted)
                        .group_color(k.c.text_accent),
                )
                .a11y_hidden()
        });
    let label = format!(
        "{} {} · {meta}",
        t("connWin.home.connections.open"),
        conn.name
    );
    let mut button =
        HeadlessButton::new(k.apply_hover_motion(row_el).help(label.clone())).label(label);
    if let Some(on_connect) = host.on_connect.clone() {
        let id = conn.id.clone();
        button = button.on_press(move |s: &mut S| on_connect(s, id.clone()));
    }
    button
        .build()
        .disabled(status == CardConnectionStatus::Connecting)
}

/// Build the section. `loading` and empty results are honest states, never
/// faked data or IPC calls.
pub fn connection_card_list<S: 'static>(
    vm: &ConnectionCardListVm,
    dark: bool,
    host: ConnectionCardListHostPort<S>,
) -> El {
    ranked_connection_card_list(vm, dark, host, &[])
}

pub(crate) fn ranked_connection_card_list<S: 'static>(
    vm: &ConnectionCardListVm,
    dark: bool,
    host: ConnectionCardListHostPort<S>,
    recent: &[String],
) -> El {
    let k = kit(dark);
    let mut filtered = ordered(&vm.connections, &vm.filter.text);
    // Stable ties preserve the persisted connection timestamp and display name.
    if !recent.is_empty() {
        filtered.sort_by_cached_key(|row| {
            (
                !row.pinned,
                recent
                    .iter()
                    .position(|id| *id == row.id)
                    .unwrap_or(usize::MAX),
            )
        });
    }
    let visible_count = if vm.expanded {
        filtered.len()
    } else {
        filtered.len().min(COLLAPSED_COUNT)
    };

    let mut header = row()
        .key("connections-section-header")
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .center_y()
        .child(
            text(t("hub.frequent"))
                .key("connections-section-title")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .grow(1.0)
                .min_w(0.0),
        );

    let mut filter_field = TextField::new("home-connections-filter", &vm.filter)
        .height(28.0)
        .grow()
        .placeholder(t("connWin.home.connections.filter"));
    if let Some(accessor) = host.filter_edit.clone() {
        filter_field = filter_field.on_edit(rune::edit_access(move |s: &mut S| accessor(s)));
    } else {
        filter_field = filter_field.disabled(true);
    }
    let mut filter = row()
        .w(224.0)
        .h(28.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .fill(k.c.surface_base)
        .border(1.0, k.c.border_base)
        .child(icon(&ICON_SEARCH, 13.0).color(k.c.text_muted))
        .child(filter_field.build(dark));
    if !vm.filter.text.is_empty() {
        let mut clear_button = Button::new("×")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .icon(&ICON_X)
            .help(t("connWin.home.connections.clearFilter").to_owned());
        if let Some(on_filter) = host.on_filter.clone() {
            clear_button = clear_button.on_press(move |s: &mut S| on_filter(s, String::new()));
        }
        let clear = clear_button
            .build(k)
            .key("home-connections-filter-clear")
            .w(16.0)
            .h(16.0);
        filter = filter.child(clear);
    }
    header = header.child(filter);

    let header_button = |key: &str,
                         marker: &str,
                         label: &str,
                         primary: bool,
                         handler: &Option<Rc<dyn Fn(&mut S)>>| {
        let (glyph, icon_ink, ink) = if primary {
            (&ICON_PLUS, k.c.text_inverse, k.c.text_inverse)
        } else {
            (&ICON_DOWNLOAD, k.c.text_muted, k.c.text_base)
        };
        let mut content = row()
            .key(key)
            .child(row().key(marker).a11y_hidden())
            .h(28.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .gap(6.0)
            .center_y()
            .px(8.0)
            .focus_ring(2.0, 0.0, k.c.text_accent)
            .child(icon(glyph, 13.0).color(icon_ink).group_color(ink))
            .child(text(label).font(k.ty.text_xsmall).color(ink));
        if primary {
            content = content.fill(k.c.text_accent).hover(k.c.submit_hover);
        } else {
            content = content.hover(k.c.surface_raised).hover_group_pointer();
        }
        let mut button = HeadlessButton::new(k.apply_hover_motion(content)).label(label);
        if let Some(handler) = handler.clone() {
            button = button.on_press(move |s: &mut S| handler(s));
        }
        button.build()
    };
    if vm.can_import {
        header = header.child(header_button(
            "import-connections",
            "empty-import-connections-button",
            t("common.importConnections"),
            false,
            &host.on_import,
        ));
    }
    header = header.child(header_button(
        "connection-new",
        "empty-new-connection-button",
        t("common.newConnection"),
        true,
        &host.on_new_connection,
    ));

    let mut section = col()
        .key("home-connections-section")
        .w_full()
        .gap(10.0)
        .child(header);

    // Use the available content lane, excluding the navigator. Empty slots
    // keep an incomplete final row aligned when the filter changes.
    let width = rune::memo::layout_size("connections-card-list").map_or(0., |size| size[0]);
    let columns = if width >= 920. {
        3
    } else if width >= 600. {
        2
    } else {
        1
    };
    let mut list = col().key("connections-card-list").w_full().gap(10.);
    for chunk in filtered[..visible_count].chunks(columns) {
        let mut line = row().w_full().gap(10.);
        for conn in chunk {
            let status = vm.active.get(&conn.id).copied().unwrap_or_default();
            line = line.child(
                col()
                    .w(0.)
                    .grow(1.)
                    .min_w(0.)
                    .child(card(conn, status, dark, &host)),
            );
        }
        for _ in chunk.len()..columns {
            line = line.child(col().w(0.).grow(1.).a11y_hidden());
        }
        list = list.child(line);
    }
    if filtered.is_empty() {
        let mut empty = col()
            .key("home-connections-no-match")
            .w_full()
            .gap(4.0)
            .center()
            .child(icon(&ICON_SEARCH, 20.0).color(k.c.text_muted));
        empty = empty.child(
            text(t("connWin.home.connections.noMatch").replace("{query}", vm.filter.text.trim()))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
        if vm.can_import {
            empty = empty.child(
                text(t("common.importConnections"))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            );
        }
        list = list.child(empty);
    }
    if vm.loading {
        list = list.child(
            text(t("conn.connecting"))
                .key("connections-loading")
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    }
    section = section.child(list);

    if filtered.len() > COLLAPSED_COUNT || (vm.expanded && !filtered.is_empty()) {
        let show_all_label = if vm.expanded {
            t("connWin.home.connections.showLess").to_owned()
        } else {
            t("connWin.home.connections.showAll").replace("{count}", &filtered.len().to_string())
        };
        let mut show_all = super::link_button("connections-show-all", 6.0, k.c.text_accent)
            .child(row().key("home-connections-show-all").a11y_hidden())
            .fill(k.c.surface_base)
            .gap(6.0)
            .label(show_all_label.clone())
            .focusable(true)
            .child(
                text(show_all_label)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_accent),
            );
        if let Some(on_expand) = host.on_expand.clone() {
            let expanded = vm.expanded;
            show_all = show_all.on_press(move |s: &mut S| on_expand(s, !expanded));
        }
        section = section.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(
                        t("connWin.home.connections.showing")
                            .replace("{visible}", &visible_count.to_string())
                            .replace("{total}", &filtered.len().to_string()),
                    )
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
                )
                .child(show_all),
        );
    }
    section
}
