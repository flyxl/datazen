//! Port of `packages/frontend/src/windows/connection/navigator/NavigatorTreeRow.tsx`.
//!
//! Renders the React `UnifiedRow` variants and emits primary [`RowAction`]s.
//! The Navigator host binds context menus and drag gestures to the rendered
//! rows. ARIA level and visual indent remain independent during search.

use rune::{col, icon, row, text, El, TextStyle};
use rune_kit::Kit;

use crate::i18n::t;
use crate::icons::{
    ICON_BRACES, ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_CONNECTIONS, ICON_EYE, ICON_FOLDER,
    ICON_FOLDER_OPEN, ICON_HASH, ICON_PLUS, ICON_SHAPES, ICON_TABLE_2, ICON_X, ICON_ZAP,
};
use crate::ui::kit::kit;

use super::types::NAVIGATOR_ROW_HEIGHT;

mod actions;
mod aria;

pub use actions::{RowAction, TreeRowHostPort};
pub use aria::{
    aria_expanded, aria_level_of, indent_of, is_decoration, is_navigator_branch, searched,
    section_group_key, RowConnectionStatus, RowKind, RowVm, PINNED_GROUP_KEY, RECENT_GROUP_KEY,
    TREE_TOP_LEVEL,
};

fn marker(key: &str) -> El {
    row().key(key).absolute(0.0, 0.0).a11y_hidden()
}

fn chevron(expanded: bool, k: &Kit) -> El {
    icon(
        if expanded {
            &ICON_CHEVRON_DOWN
        } else {
            &ICON_CHEVRON_RIGHT
        },
        12.0,
    )
    .color(k.c.text_muted)
}

fn tree_item(key: &str, row_vm: &RowVm, label: &str, fill: rune::Color, dark: bool) -> El {
    let palette = crate::ui::theme::colors(dark);
    let mut el = row()
        .key(key)
        .w_full()
        .h(NAVIGATOR_ROW_HEIGHT)
        .min_h(NAVIGATOR_ROW_HEIGHT)
        .pl(match row_vm.kind {
            RowKind::Group { .. } | RowKind::Section { .. } => 8.0,
            _ => super::utils::depth_padding(row_vm.depth) * 16.0,
        })
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .fill(fill);
    if !is_decoration(row_vm) {
        el = match row_vm.kind {
            RowKind::Connection {
                is_selected: true, ..
            }
            | RowKind::Group {
                drop_target: true, ..
            } => el,
            RowKind::Group { .. } | RowKind::Section { .. } => {
                el.hover(palette.surface_raised.alpha(0.5))
            }
            _ => el.hover(palette.surface_raised),
        };
        el = el
            .cursor(rune::Cursor::Pointer)
            .role("treeitem")
            .label(label)
            .level(aria_level_of(row_vm) as u32)
            .focusable(true)
            .tab_index(-1);
        if let Some(expanded) = aria_expanded(row_vm) {
            el = el.expanded(expanded);
        }
    }
    el
}

pub fn navigator_tree_row<S: 'static>(vm: &RowVm, dark: bool, host: &TreeRowHostPort<S>) -> El {
    let k = kit(dark);
    let palette = crate::ui::theme::colors(dark);
    let normal = palette.surface;
    let hover_fill = normal;
    let body = TextStyle::new(13.0, 400.0).lh(18.0);
    let medium = TextStyle::new(13.0, 500.0).lh(18.0);
    let semibold = TextStyle::new(13.0, 600.0).lh(18.0);
    let small = TextStyle::new(11.0, 400.0).lh(15.0);
    match &vm.kind {
        RowKind::Section {
            section,
            display_name,
            count,
            expanded,
        } => {
            let key = format!("nav-tree-section-{section}");
            let mut el = tree_item(&key, vm, display_name, hover_fill, dark)
                .tab_index(0)
                .child(marker("data-section-header"))
                .child(chevron(*expanded, k))
                .child(
                    icon(&ICON_FOLDER_OPEN, 14.0)
                        .color(k.c.warning.fg)
                        .a11y_hidden(),
                )
                .child(
                    text(display_name.to_uppercase())
                        .font(TextStyle::new(11.0, 600.0).lh(15.0))
                        .color(palette.fg_muted),
                )
                .child(
                    text(format!("({count})"))
                        .font(small)
                        .color(palette.fg_muted),
                );
            if let Some(on_action) = host.on_action.clone() {
                let group = section_group_key(section).to_owned();
                el = el
                    .on_press(move |s: &mut S| on_action(s, RowAction::ToggleGroup(group.clone())));
            }
            el = el.on_key({
                let group = section_group_key(section).to_owned();
                let on_action = host.on_action.clone();
                let expanded = *expanded;
                move |s: &mut S, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
                    let toggle = ev.key == rune::Key::Enter
                        || matches!(&ev.key, rune::Key::Text(text) if text == " ")
                        || (ev.key == rune::Key::Left && expanded)
                        || (ev.key == rune::Key::Right && !expanded);
                    if toggle {
                        if let Some(on_action) = &on_action {
                            on_action(s, RowAction::ToggleGroup(group.clone()));
                        }
                        return true;
                    }
                    false
                }
            });
            el
        }
        RowKind::Group {
            group_name,
            display_name,
            count,
            expanded,
            drop_target,
        } => {
            let key = format!("nav-tree-group-{group_name}");
            let fill = if *drop_target {
                k.alpha(k.c.text_accent, 0.2)
            } else {
                hover_fill
            };
            let mut el = tree_item(&key, vm, display_name, fill, dark)
                .child(marker("data-group-header"))
                .child(chevron(*expanded, k))
                .child(
                    icon(&ICON_FOLDER_OPEN, 14.0)
                        .color(k.c.warning.fg)
                        .a11y_hidden(),
                )
                .child(text(display_name.clone()).font(semibold).color(palette.fg))
                .child(
                    text(format!("({count})"))
                        .font(small)
                        .color(palette.fg_muted),
                );
            if *drop_target {
                el = el.radius(2.0).border(1.0, k.c.text_accent);
            }
            if let Some(on_action) = host.on_action.clone() {
                let group = group_name.clone();
                let key_group = group.clone();
                let key_action = on_action.clone();
                let expanded = *expanded;
                el = el
                    .on_press(move |s: &mut S| on_action(s, RowAction::ToggleGroup(group.clone())))
                    .on_key(move |s: &mut S, ev, _| {
                        if ev.key == rune::Key::Enter
                            || (ev.key == rune::Key::Left && expanded)
                            || (ev.key == rune::Key::Right && !expanded)
                        {
                            key_action(s, RowAction::ToggleGroup(key_group.clone()));
                            return true;
                        }
                        false
                    });
            }
            el
        }
        RowKind::Connection {
            id,
            name,
            section_group,
            is_selected,
            status,
            expanded,
            match_reason,
            match_context,
            drop_before,
            drop_after,
            engine,
            ..
        } => {
            // A connection can be painted in both the Recent shortcut section
            // and its folder/ungrouped section. `row_key` qualifies by section
            // for exactly this reason; the painted row must do the same or the
            // runtime renames the second row and pointer tests hit the wrong one.
            let key = match section_group {
                Some(group) if !group.is_empty() => format!("nav-conn-{group}-{id}"),
                _ => format!("nav-conn-{id}"),
            };
            let fill = if *is_selected {
                palette.accent.alpha(0.10)
            } else {
                hover_fill
            };
            let mut el = tree_item(&key, vm, name, fill, dark)
                .hover_group_pointer()
                .focus_selected(*is_selected)
                .child(marker("data-conn-item"));
            el = el.child(
                row()
                    .absolute(0.0, 0.0)
                    .w(if *is_selected { 3.0 } else { 2.0 })
                    .h_full()
                    .fill(crate::views::hub::connection_ink(id, dark))
                    .a11y_hidden(),
            );
            if *drop_before {
                el = el.child(
                    row()
                        .key("nav-conn-drop-before")
                        .pin(Some(8.0), Some(0.0), Some(8.0), None)
                        .h(2.0)
                        .radius(1.0)
                        .fill(k.c.text_accent)
                        .a11y_hidden(),
                );
            }
            let mut toggle = row()
                .key(match section_group {
                    Some(group) if !group.is_empty() => format!("nav-conn-toggle-{group}-{id}"),
                    _ => format!("nav-conn-toggle-{id}"),
                })
                .w(16.0)
                .h(16.0)
                .center()
                .label(t(if *expanded {
                    "erDiagram.collapse"
                } else {
                    "erDiagram.expand"
                }))
                .focusable(true)
                .tab_index(-1)
                .hover_group_pointer()
                .child(chevron(*expanded, k).group_color(palette.fg));
            if let Some(on_action) = host.on_action.clone() {
                let connection_id = id.clone();
                let section = section_group.clone().unwrap_or_default();
                let connected = *status == RowConnectionStatus::Connected;
                let (action_id, action_section, connected_flag) =
                    (connection_id.clone(), section.clone(), connected);
                toggle = toggle.on_press(move |s: &mut S| {
                    if connected_flag {
                        on_action(
                            s,
                            RowAction::ToggleConnection {
                                connection_id: action_id.clone(),
                                section_group: action_section.clone(),
                            },
                        );
                    } else {
                        on_action(s, RowAction::OpenConnection(action_id.clone()));
                    }
                });
            }
            el = el
                .child(toggle)
                .child(crate::components::db_type_badge::navigator_badge(
                    engine, id, dark,
                ))
                .child(
                    text(name.clone())
                        .font(medium)
                        .group_color(palette.fg)
                        .color(if *is_selected {
                            palette.fg
                        } else {
                            palette.fg_secondary
                        })
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate(),
                )
                .children(
                    super::tree_status_dot::render_connection_status(id, *status, dark)
                        .map(|dot| dot.key(format!("conn-status-{id}")).role("img")),
                );
            if let Some(reason) = match_reason {
                el = el.child(
                    row()
                        .key("nav-conn-match")
                        .label(reason.clone())
                        .a11y_hidden(),
                );
                if let Some(context) = match_context {
                    el = el.child(
                        row()
                            .key("nav-conn-match-context")
                            .label(context.clone())
                            .a11y_hidden(),
                    );
                }
            }
            if *drop_after {
                el = el.child(
                    row()
                        .key("nav-conn-drop-after")
                        .pin(Some(8.0), None, Some(8.0), Some(0.0))
                        .h(2.0)
                        .radius(1.0)
                        .fill(k.c.text_accent)
                        .a11y_hidden(),
                );
            }
            if let Some(on_action) = host.on_action.clone() {
                let id = id.clone();
                let keyboard_action = on_action.clone();
                let keyboard_id = id.clone();
                el = el
                    .on_press(move |s: &mut S| {
                        on_action(s, RowAction::SelectConnection(id.clone()))
                    })
                    .on_key(move |s: &mut S, ev, _| {
                        if ev.key != rune::Key::Enter {
                            return false;
                        }
                        keyboard_action(s, RowAction::SelectConnection(keyboard_id.clone()));
                        true
                    });
            }
            el
        }
        RowKind::Db {
            connection_id,
            db_name,
            expanded,
            loading,
            is_open,
            ..
        } => {
            let key = format!("nav-tree-db-{db_name}");
            let mut el = tree_item(&key, vm, db_name, hover_fill, dark)
                .child(marker("schema-tree-node"))
                .child(chevron(*expanded, k))
                .child(
                    icon(&ICON_CONNECTIONS, 14.0)
                        .color(k.c.success.fg)
                        .a11y_hidden(),
                )
                .child(
                    text(db_name.clone())
                        .font(body)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if *loading {
                el = el.child(
                    row()
                        .key("nav-tree-loading-dot")
                        .w(8.0)
                        .h(8.0)
                        .radius(4.0)
                        .fill(k.c.text_muted),
                );
            } else if *is_open {
                el = el.child(
                    row()
                        .key("data-db-open")
                        .w(6.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(k.c.success.fg)
                        .label(t("schemaTree.databaseOpenAria").to_owned())
                        .role("img"),
                );
            }
            if let Some(on_action) = host.on_action.clone() {
                let (connection_id, db_name) = (connection_id.clone(), db_name.clone());
                el = el.on_press(move |st: &mut S| {
                    on_action(
                        st,
                        RowAction::ToggleDatabase {
                            connection_id: connection_id.clone(),
                            db_name: db_name.clone(),
                        },
                    )
                });
            }
            el
        }
        RowKind::Schema {
            schema_name,
            db_name,
            connection_id,
            ..
        } => {
            let key = format!("nav-tree-schema-{schema_name}");
            let label = if schema_name.is_empty() {
                t("common.default")
            } else {
                schema_name
            };
            let mut el = tree_item(&key, vm, label, hover_fill, dark)
                .child(marker("schema-tree-node"))
                .child(chevron(aria_expanded(vm).unwrap_or(false), k))
                .child(
                    icon(&ICON_FOLDER_OPEN, 14.0)
                        .color(k.c.success.fg)
                        .a11y_hidden(),
                )
                .child(
                    text(label.to_owned())
                        .font(body)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(on_action) = host.on_action.clone() {
                let key = format!("{connection_id}::{db_name}::{schema_name}");
                el = el
                    .on_press(move |s: &mut S| on_action(s, RowAction::ToggleSchema(key.clone())));
            }
            el
        }
        RowKind::Category {
            key,
            cat_id,
            label_key,
            ..
        } => {
            let row_key = format!("nav-tree-category-{cat_id}");
            let label = t(label_key);
            let (glyph, color) = relation_icon(cat_id, k);
            let mut el = tree_item(&row_key, vm, label, hover_fill, dark)
                .child(marker("schema-tree-node"))
                .child(chevron(aria_expanded(vm).unwrap_or(false), k))
                .child(icon(glyph, 14.0).color(color).a11y_hidden())
                .child(
                    text(label.to_owned())
                        .font(body)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(on_action) = host.on_action.clone() {
                let (key, cat) = (key.clone(), cat_id.clone());
                el = el.on_press(move |s: &mut S| {
                    on_action(
                        s,
                        RowAction::ToggleCategory {
                            key: key.clone(),
                            cat_id: cat.clone(),
                        },
                    )
                });
            }
            el
        }
        RowKind::Table {
            name,
            schema,
            cat_id,
            is_selected,
            db_name,
            ..
        } => {
            let key = format!("nav-tree-table-{name}");
            let fill = if *is_selected {
                palette.surface_raised
            } else {
                hover_fill
            };
            let (glyph, color) = relation_icon(cat_id, k);
            let mut el = tree_item(&key, vm, name, fill, dark)
                .child(marker("schema-tree-node"))
                .child(icon(glyph, 14.0).color(color).a11y_hidden())
                .child(
                    text(name.clone())
                        .font(body)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(on_action) = host.on_action.clone() {
                let (n, s, d) = (name.clone(), schema.clone(), db_name.clone());
                el = el.on_press(move |st: &mut S| {
                    on_action(
                        st,
                        RowAction::SelectTable {
                            name: n.clone(),
                            schema: s.clone(),
                            database: d.clone(),
                        },
                    )
                });
            }
            el
        }
        RowKind::Object { name, cat_id, .. } => {
            let key = format!("nav-tree-object-{name}");
            let mut el = tree_item(&key, vm, name, hover_fill, dark)
                .child(marker("schema-tree-node"))
                .child({
                    let (glyph, ink) = relation_icon(cat_id, k);
                    icon(glyph, 14.0).color(ink)
                })
                .child(
                    text(name.clone())
                        .font(body)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(on_action) = host.on_action.clone().filter(|_| cat_id != "sequence") {
                el = el.on_press(move |s: &mut S| on_action(s, RowAction::SelectObject));
            }
            el
        }
        RowKind::KvDb {
            connection_id,
            db_name,
            count,
            is_selected,
            ..
        } => {
            let key = format!("nav-tree-kv-{db_name}");
            let mut el = tree_item(&key, vm, db_name, hover_fill, dark)
                .focus_selected(*is_selected)
                .child(marker("schema-tree-node"))
                .child(
                    icon(&ICON_CONNECTIONS, 14.0)
                        .color(rune::color::hex("#2dd4bf").unwrap_or(k.c.success.fg))
                        .a11y_hidden(),
                )
                .child(
                    text(db_name.clone())
                        .font(body)
                        .grow(1.0)
                        .color(palette.fg_secondary)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(count) = count {
                el = el.child(
                    text(format!("({count})"))
                        .key(format!("kv-db-count-{db_name}"))
                        .font(small)
                        .shrink()
                        .color(palette.fg_muted),
                );
            }
            if let Some(on_action) = host.on_action.clone() {
                let (id, db) = (connection_id.clone(), db_name.clone());
                el = el.on_press(move |s: &mut S| {
                    on_action(
                        s,
                        RowAction::SelectKvDb {
                            connection_id: id.clone(),
                            db_name: db.clone(),
                        },
                    )
                });
            }
            el
        }
        RowKind::DbLoading { owner_key } => tree_item(
            &format!("nav-tree-loading-{owner_key}"),
            vm,
            owner_key,
            hover_fill,
            dark,
        )
        .child(icon(&ICON_FOLDER, 12.0).color(k.c.text_muted))
        .child(
            text(t("common.loading"))
                .font(body)
                .color(palette.fg_secondary)
                .min_w(0.0)
                .truncate(),
        ),
        RowKind::DbError { message } => tree_item("db-load-error", vm, message, hover_fill, dark)
            .child(icon(&ICON_X, 14.0).color(k.c.danger.fg))
            .child(
                text(t("schema.loadTablesFailed"))
                    .font(k.ty.text_small)
                    .color(k.c.danger.fg)
                    .wrap(),
            )
            .child(
                text(message.clone())
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            ),
        RowKind::NamespaceNode {
            name,
            expanded,
            is_leaf,
            key,
            ..
        } => {
            if *is_leaf {
                let leaf_key = format!("nav-tree-namespace-leaf-{name}");
                let mut el = tree_item(&leaf_key, vm, name, hover_fill, dark)
                    .child(marker("schema-tree-node"));
                if let Some(on_action) = host.on_action.clone() {
                    let (n, d) = (name.clone(), db_name_from_segments(key));
                    el = el.on_press(move |s: &mut S| {
                        on_action(
                            s,
                            RowAction::SelectTable {
                                name: n.clone(),
                                schema: None,
                                database: d.clone(),
                            },
                        )
                    });
                }
                el.child(icon(&ICON_TABLE_2, 14.0).color(k.c.text_accent))
                    .child(
                        text(name.clone())
                            .font(body)
                            .color(palette.fg_secondary)
                            .min_w(0.0)
                            .truncate(),
                    )
            } else {
                let row_key = format!("nav-tree-namespace-{key}");
                let mut el = tree_item(&row_key, vm, name, hover_fill, dark)
                    .child(marker("schema-tree-node"))
                    .child(chevron(*expanded, k))
                    .child(icon(&ICON_FOLDER, 14.0).color(k.c.warning.fg))
                    .child(
                        text(name.clone())
                            .font(body)
                            .color(palette.fg_secondary)
                            .min_w(0.0)
                            .truncate(),
                    );
                if let Some(on_action) = host.on_action.clone() {
                    let key = key.clone();
                    el = el.on_press(move |s: &mut S| {
                        on_action(s, RowAction::ToggleNamespace(key.clone()))
                    });
                }
                el
            }
        }
        RowKind::EmptyGroup {
            group_name,
            drop_target,
        } => {
            let key = format!(
                "nav-tree-empty-group-{}",
                group_name.as_deref().unwrap_or("none")
            );
            let fill = if *drop_target {
                k.alpha(k.c.text_accent, 0.2)
            } else {
                normal
            };
            let mut el = tree_item(&key, vm, "", fill, dark);
            if *drop_target {
                el = el.radius(2.0).border(1.0, k.c.text_accent);
            }
            el.child(
                text(t("main.noConnections"))
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            )
        }
        RowKind::NoConnections => {
            let mut button = row()
                .key("new-connection-button")
                .mt(12.0)
                .h(30.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(crate::ui::BUTTON_RADIUS)
                .role("button")
                .label(t("main.createFirst"))
                .focusable(true)
                .hover(palette.surface_raised)
                .child(icon(&ICON_PLUS, 14.0).color(k.c.text_accent))
                .child(
                    text(t("main.createFirst"))
                        .font(k.ty.text_small)
                        .color(palette.fg_muted),
                );
            if let Some(on_action) = host.on_action.clone() {
                button = button.on_press(move |s: &mut S| on_action(s, RowAction::NewConnection));
            }
            col()
                .key("nav-tree-no-connections")
                .w_full()
                .px(16.0)
                .py(48.0)
                .items_center()
                .child(
                    text(t("main.noConnections"))
                        .font(body)
                        .color(palette.fg_muted),
                )
                .child(button)
        }
    }
}

fn db_name_from_segments(key: &str) -> String {
    key.split("::").next().unwrap_or("").to_owned()
}

fn relation_icon(category: &str, k: &Kit) -> (&'static rune::Icon, rune::Color) {
    match category {
        "views" => (
            &ICON_EYE,
            rune::color::hex("#c084fc").unwrap_or(k.c.info.fg),
        ),
        "function" => (
            &ICON_BRACES,
            rune::color::hex("#fb923c").unwrap_or(k.c.warning.fg),
        ),
        "procedure" => (
            &ICON_BRACES,
            rune::color::hex("#34d399").unwrap_or(k.c.success.fg),
        ),
        "sequence" => (
            &ICON_HASH,
            rune::color::hex("#22d3ee").unwrap_or(k.c.info.fg),
        ),
        "trigger" => (
            &ICON_ZAP,
            rune::color::hex("#fbbf24").unwrap_or(k.c.warning.fg),
        ),
        "type" => (
            &ICON_SHAPES,
            rune::color::hex("#f472b6").unwrap_or(k.c.info.fg),
        ),
        _ => (&ICON_TABLE_2, k.c.text_accent),
    }
}
