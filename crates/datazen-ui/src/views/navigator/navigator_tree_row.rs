//! Port of `packages/frontend/src/windows/connection/navigator/NavigatorTreeRow.tsx`.
//!
//! Renders the React `UnifiedRow` variants and emits primary [`RowAction`]s.
//! The Navigator host binds context menus and drag gestures to the rendered
//! rows. ARIA level and visual indent remain independent during search.

use crate::ui::typography;
use crate::ui::typography::styled_text;
use crate::ui::typography::KitText;
use rune::{icon, row, text, El, TextStyle};
use rune_kit::Kit;

use crate::i18n::t;
use crate::icons::{
    ICON_BRACES, ICON_CHEVRON_DOWN, ICON_CHEVRON_RIGHT, ICON_CONNECTIONS, ICON_EYE, ICON_FOLDER,
    ICON_FOLDER_OPEN, ICON_HASH, ICON_PLUS, ICON_SHAPES, ICON_TABLE_2, ICON_X, ICON_ZAP,
};
use crate::ui::kit::kit;

use super::types::NAVIGATOR_ROW_HEIGHT;

mod actions;
pub use super::build_flat_rows::deps::locator::{PINNED_GROUP_KEY, RECENT_GROUP_KEY};
pub use super::tree_row_aria::{
    aria_expanded, aria_level_of, indent_of, is_decoration, is_navigator_branch, searched,
    TREE_TOP_LEVEL,
};
use super::tree_status_dot::ConnectionStatus;
use super::types::NavigatorRow;
pub use actions::{DropMarker, RowAction, TreeRowHostPort};

pub fn section_group_key(section: &str) -> &'static str {
    if section == "pinned" {
        PINNED_GROUP_KEY
    } else {
        RECENT_GROUP_KEY
    }
}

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

fn tree_item(
    vm: &NavigatorRow,
    key: &str,
    label: &str,
    fill: rune::Color,
    dark: bool,
    drop_marker: DropMarker,
) -> El {
    let palette = crate::ui::theme::colors(dark);
    let mut el = crate::ui::layout::full_row(key)
        .h(NAVIGATOR_ROW_HEIGHT)
        .min_h(NAVIGATOR_ROW_HEIGHT)
        .pl(match vm {
            NavigatorRow::Group { .. } | NavigatorRow::Section { .. } => 8.0,
            _ => super::utils::depth_padding(vm.depth()) * 16.0,
        })
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .fill(fill);
    if !is_decoration(vm) {
        el = match vm {
            NavigatorRow::Connection {
                is_selected: true, ..
            } => el,
            NavigatorRow::Group { .. } if drop_marker == DropMarker::Group => el,
            NavigatorRow::Group { .. } | NavigatorRow::Section { .. } => {
                el.hover(palette.surface_raised.alpha(0.5))
            }
            _ => el.hover(palette.surface_raised),
        };
        el = el
            .cursor(rune::Cursor::Pointer)
            .role("treeitem")
            .label(label)
            .level(aria_level_of(vm) as u32)
            .focusable(true)
            .tab_index(-1);
        if let Some(expanded) = aria_expanded(vm) {
            el = el.expanded(expanded);
        }
    }
    el
}

pub fn navigator_tree_row<S: 'static>(
    vm: &NavigatorRow,
    dark: bool,
    host: &TreeRowHostPort<S>,
) -> El {
    let k = kit(dark);
    let palette = crate::ui::theme::colors(dark);
    let normal = palette.surface;
    let hover_fill = normal;
    let body = TextStyle::new(13.0, 400.0).lh(18.0);
    let medium = TextStyle::new(13.0, 500.0).lh(18.0);
    let semibold = TextStyle::new(13.0, 600.0).lh(18.0);
    let small = TextStyle::new(11.0, 400.0).lh(15.0);
    let item =
        |key: &str, label: &str, fill| tree_item(vm, key, label, fill, dark, host.drop_marker);
    let node = |key: &str, name: &str, fill, expanded: Option<bool>, glyph: El| {
        let mut el = item(key, name, fill).child(marker("schema-tree-node"));
        if let Some(open) = expanded {
            el = el.child(chevron(open, k));
        }
        el.child(glyph).child(
            styled_text(name.to_owned(), body, palette.fg_secondary)
                .min_w(0.0)
                .truncate(),
        )
    };
    let drop_target = host.drop_marker == DropMarker::Group;
    match vm {
        NavigatorRow::Section {
            section,
            display_name,
            count,
            expanded,
            ..
        } => {
            let key = format!("nav-tree-section-{section}");
            let mut el = item(&key, display_name, hover_fill)
                .tab_index(0)
                .child(marker("data-section-header"))
                .child(chevron(*expanded, k))
                .child(
                    icon(&ICON_FOLDER_OPEN, 14.0)
                        .color(k.c.warning.fg)
                        .a11y_hidden(),
                )
                .child(styled_text(
                    display_name.to_uppercase(),
                    TextStyle::new(11.0, 600.0).lh(15.0),
                    palette.fg_muted,
                ))
                .child(styled_text(format!("({count})"), small, palette.fg_muted));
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
        NavigatorRow::Group {
            group_name,
            display_name,
            count,
            expanded,
            ..
        } => {
            let key = format!("nav-tree-group-{group_name}");
            let fill = if drop_target {
                k.alpha(k.c.text_accent, 0.2)
            } else {
                hover_fill
            };
            let mut el = item(&key, display_name, fill)
                .child(marker("data-group-header"))
                .child(chevron(*expanded, k))
                .child(
                    icon(&ICON_FOLDER_OPEN, 14.0)
                        .color(k.c.warning.fg)
                        .a11y_hidden(),
                )
                .child(styled_text(display_name.clone(), semibold, palette.fg))
                .child(styled_text(format!("({count})"), small, palette.fg_muted));
            if drop_target {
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
        NavigatorRow::Connection {
            id,
            name,
            section_group,
            is_selected,
            status,
            expanded,
            match_payload,
            engine,
            ..
        } => {
            let status = ConnectionStatus::from_str(Some(status));
            let key = if section_group.is_empty() {
                format!("nav-conn-{id}")
            } else {
                format!("nav-conn-{section_group}-{id}")
            };
            let fill = if *is_selected {
                palette.accent.alpha(0.10)
            } else {
                hover_fill
            };
            let mut el = item(&key, name, fill)
                .hover_group_pointer()
                .focus_selected(*is_selected)
                .child(marker("data-conn-item"));
            if host.drop_marker == DropMarker::Before {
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
            let toggle = row()
                .key(if section_group.is_empty() {
                    format!("nav-conn-toggle-{id}")
                } else {
                    format!("nav-conn-toggle-{section_group}-{id}")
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
            let toggle = host.press(toggle, || {
                if status == ConnectionStatus::Connected {
                    RowAction::ToggleConnection {
                        connection_id: id.clone(),
                        section_group: section_group.clone(),
                    }
                } else {
                    RowAction::OpenConnection(id.clone())
                }
            });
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
                    super::tree_status_dot::render_connection_status(id, status, dark)
                        .map(|dot| dot.key(format!("conn-status-{id}")).role("img")),
                );
            if let Some(hit) = match_payload {
                el = el
                    .child(
                        row()
                            .key("nav-conn-match")
                            .label(format!("{:?}", hit.reason).to_ascii_lowercase())
                            .a11y_hidden(),
                    )
                    .child(
                        row()
                            .key("nav-conn-match-context")
                            .label(hit.context.clone())
                            .a11y_hidden(),
                    );
            }
            if host.drop_marker == DropMarker::After {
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
        NavigatorRow::Db {
            connection_id,
            db_name,
            expanded,
            loading,
            is_open,
            ..
        } => {
            let mut el = node(
                &format!("nav-tree-db-{db_name}"),
                db_name,
                hover_fill,
                Some(*expanded),
                icon(&ICON_CONNECTIONS, 14.0)
                    .color(k.c.success.fg)
                    .a11y_hidden(),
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
            host.press(el, || RowAction::ToggleDatabase {
                connection_id: connection_id.clone(),
                db_name: db_name.clone(),
            })
        }
        NavigatorRow::Schema {
            schema_name,
            db_name,
            connection_id,
            ..
        } => {
            let label = if schema_name.is_empty() {
                t("common.default")
            } else {
                schema_name
            };
            let el = node(
                &format!("nav-tree-schema-{schema_name}"),
                label,
                hover_fill,
                Some(aria_expanded(vm).unwrap_or(false)),
                icon(&ICON_FOLDER_OPEN, 14.0)
                    .color(k.c.success.fg)
                    .a11y_hidden(),
            );
            host.press(el, || {
                RowAction::ToggleSchema(format!("{connection_id}::{db_name}::{schema_name}"))
            })
        }
        NavigatorRow::Category {
            key,
            cat_id,
            cat_label_key,
            ..
        } => {
            let (glyph, color) = relation_icon(cat_id, k);
            let el = node(
                &format!("nav-tree-category-{cat_id}"),
                t(cat_label_key),
                hover_fill,
                Some(aria_expanded(vm).unwrap_or(false)),
                icon(glyph, 14.0).color(color).a11y_hidden(),
            );
            host.press(el, || RowAction::ToggleCategory {
                key: key.clone(),
                cat_id: (*cat_id).to_owned(),
            })
        }
        NavigatorRow::Table {
            item: table,
            cat_id,
            is_selected,
            db_name,
            ..
        } => {
            let name = &table.name;
            let (glyph, color) = relation_icon(cat_id, k);
            let el = node(
                &format!("nav-tree-table-{name}"),
                name,
                if *is_selected {
                    palette.surface_raised
                } else {
                    hover_fill
                },
                None,
                icon(glyph, 14.0).color(color).a11y_hidden(),
            );
            host.press(el, || RowAction::SelectTable {
                name: name.clone(),
                schema: table.schema.clone(),
                database: db_name.clone(),
            })
        }
        NavigatorRow::Object { obj, cat_id, .. } => {
            let name = &obj.name;
            let (glyph, ink) = relation_icon(cat_id, k);
            let el = node(
                &format!("nav-tree-object-{name}"),
                name,
                hover_fill,
                None,
                icon(glyph, 14.0).color(ink),
            );
            if *cat_id == "sequence" {
                el
            } else {
                host.press(el, || RowAction::SelectObject)
            }
        }
        NavigatorRow::KvDb {
            connection_id,
            db_name,
            is_selected,
            ..
        } => {
            let key = format!("nav-tree-kv-{db_name}");
            let mut el = item(&key, db_name, hover_fill)
                .focus_selected(*is_selected)
                .child(marker("schema-tree-node"))
                .child(
                    icon(&ICON_CONNECTIONS, 14.0)
                        .color(rune::color::hex("#2dd4bf").unwrap_or(k.c.success.fg))
                        .a11y_hidden(),
                )
                .child(
                    styled_text(db_name.clone(), body, palette.fg_secondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            if let Some(count) = host.kv_count {
                el = el.child(
                    styled_text(format!("({count})"), small, palette.fg_muted)
                        .key(format!("kv-db-count-{db_name}"))
                        .shrink(),
                );
            }
            host.press(el, || RowAction::SelectKvDb {
                connection_id: connection_id.clone(),
                db_name: db_name.clone(),
            })
        }
        NavigatorRow::DbLoading { owner_key, .. } => item(
            &format!("nav-tree-loading-{owner_key}"),
            owner_key,
            hover_fill,
        )
        .child(icon(&ICON_FOLDER, 12.0).color(k.c.text_muted))
        .child(
            styled_text(t("common.loading"), body, palette.fg_secondary)
                .min_w(0.0)
                .truncate(),
        ),
        NavigatorRow::DbError { message, .. } => item("db-load-error", message, hover_fill)
            .child(icon(&ICON_X, 14.0).color(k.c.danger.fg))
            .child(
                k.error_text(t("schema.loadTablesFailed"), k.ty.text_small)
                    .wrap(),
            )
            .child(typography::caption(k, message.clone())),
        NavigatorRow::NamespaceNode {
            name,
            expanded,
            is_leaf,
            key,
            ..
        } => {
            if *is_leaf {
                let el = node(
                    &format!("nav-tree-namespace-leaf-{name}"),
                    name,
                    hover_fill,
                    None,
                    icon(&ICON_TABLE_2, 14.0).color(k.c.text_accent),
                );
                host.press(el, || RowAction::SelectTable {
                    name: name.clone(),
                    schema: None,
                    database: db_name_from_segments(key),
                })
            } else {
                let el = node(
                    &format!("nav-tree-namespace-{key}"),
                    name,
                    hover_fill,
                    Some(*expanded),
                    icon(&ICON_FOLDER, 14.0).color(k.c.warning.fg),
                );
                host.press(el, || RowAction::ToggleNamespace(key.clone()))
            }
        }
        NavigatorRow::EmptyGroup { group_name, .. } => {
            let key = format!(
                "nav-tree-empty-group-{}",
                if group_name.is_empty() {
                    "none"
                } else {
                    group_name.as_str()
                }
            );
            let fill = if drop_target {
                k.alpha(k.c.text_accent, 0.2)
            } else {
                normal
            };
            let mut el = item(&key, "", fill);
            if drop_target {
                el = el.radius(2.0).border(1.0, k.c.text_accent);
            }
            el.child(typography::caption(k, t("main.noConnections")))
        }
        NavigatorRow::NoConnections { .. } => {
            let button = crate::ui::button::action("new-connection-button", t("main.createFirst"))
                .mt(12.0)
                .h(30.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(crate::ui::BUTTON_RADIUS)
                .hover(palette.surface_raised)
                .child(icon(&ICON_PLUS, 14.0).color(k.c.text_accent))
                .child(styled_text(
                    t("main.createFirst"),
                    k.ty.text_small,
                    palette.fg_muted,
                ));
            crate::ui::layout::full_column("nav-tree-no-connections")
                .px(16.0)
                .py(48.0)
                .items_center()
                .child(styled_text(t("main.noConnections"), body, palette.fg_muted))
                .child(host.press(button, || RowAction::NewConnection))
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
