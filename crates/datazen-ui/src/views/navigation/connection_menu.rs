//! Context actions for saved and active Native connection rows.
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::kit::kit;
use crate::ui::menu::{context_menu, Entry, Item};
use crate::views::navigator::native_monitor::{self, MonitorKind};
use datazen_ui_api::{
    native_connection_folders::{NativeFolderView, NativeNavigatorEdit},
    ConnectionProfile,
};
use rune::{El, PointerPress};
use std::rc::Rc;

const KEY: &str = "navigator-connection-context";

pub(crate) struct Request {
    section: Section,
    connection: Option<String>,
    id: String,
    shown_name: String,
    point: PointerPress,
    query_session: Option<u32>,
    delete_live_scope: Option<Option<datazen_ui_api::native_sql_close::Owner>>,
    filter_target: Option<datazen_ui_api::native_saved_object_filter::Target>,
    disconnect: Option<DisconnectTarget>,
    shown_rename: bool,
    shown_edit: bool,
    shown_prefix_items: (bool, bool, bool),
    lease: Rc<()>,
    origin_key: String,
    pinned: Option<(NativeFolderView, bool)>,
    connection_open: bool,
    manage_open: bool,
    server_open: bool,
    server_scope: Option<datazen_ui_api::native_navigator_objects::Attachment>,
    create_database_target: Option<datazen_ui_api::NativeQueryToolTarget>,
    create_user_target: Option<datazen_ui_api::NativeQueryToolTarget>,
    shown_inventory: Rc<()>,
}

#[derive(Clone, PartialEq, Eq)]
struct DisconnectTarget {
    generation: Option<u32>,
    native_owner: Option<datazen_ui_api::native_sql_close::Owner>,
    native_close: bool,
}

fn disconnect_target(state: &AppState, id: &str) -> Option<DisconnectTarget> {
    if !state.connection_is_open(id) || !state.session_open() || state.connect_loading.is_some() {
        return None;
    }
    let native_close = state.navigator_uses_native_sql_disconnect();
    let native_owner = native_close
        .then(|| state.desktop.native_sql_close_owner())
        .flatten();
    Some(DisconnectTarget {
        generation: state.navigator_value_search_session_generation,
        native_owner,
        native_close,
    })
}

fn name_for_id<'a>(profiles: &'a [ConnectionProfile], id: &str) -> Option<&'a str> {
    if id.is_empty() {
        return None;
    }
    let mut matching = profiles.iter().filter(|profile| profile.id == id);
    let profile = matching.next()?;
    matching.next().is_none().then_some(profile.name.as_str())
}

pub(super) fn mounted_name<'a>(state: &'a AppState, id: &str) -> Option<&'a str> {
    // Only the Native inventory already retained for rendering. Never ask
    // the adapter to reread a connection (legacy credential migration may
    // occur before an apparently redacted list is returned).
    name_for_id(state.desktop_connections.as_deref()?, id)
}

/// Only the existing live, current SQL worksheet can accept this menu action.
/// A saved profile row is not a session and must not implicitly open one.
fn query_session(state: &AppState, id: &str) -> Option<u32> {
    if !state.has_query_shortcut_context()
        || state.desktop_catalog.is_none()
        || state.desktop_connection.as_deref() != Some(id)
        || state.connect_loading.is_some()
        || state.running_close_request.is_some()
        || state.connection_dialog_open
        || state.import_dialog_open
        || state.query_database_picker_tab.is_some()
        || state.native_object_search_is_current()
        || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some()
        || state.sql.composition().is_some()
    {
        return None;
    }
    let profile = state
        .desktop_connections
        .as_deref()?
        .iter()
        .find(|profile| profile.id == id)?;
    if !profile.engine.eq_ignore_ascii_case("postgresql")
        && !profile.engine.eq_ignore_ascii_case("sqlite")
    {
        return None;
    }
    state.navigator_value_search_session_generation
}

pub(crate) fn bind(
    row: El,
    state: &AppState,
    rendered: &ConnectionProfile,
    origin_key: String,
) -> El {
    if mounted_name(state, &rendered.id) != Some(rendered.name.as_str()) {
        return row;
    }
    let rendered_section = state.active;
    let rendered_connection = state.desktop_connection.clone();
    let id = rendered.id.clone();
    let shown_name = rendered.name.clone();
    let rendered_query_session = query_session(state, &id);
    let rendered_delete_scope = super::saved_delete::scope(state, &id, &shown_name);
    let rendered_disconnect = disconnect_target(state, &id);
    let rendered_server_scope = native_monitor::scope(state, &id);
    let rendered_filter_target = super::saved_object_filter::scope(state, &id, &shown_name);
    let pinned = state.native_folders.view.as_ref().and_then(|view| {
        let pinned = view
            .navigator
            .as_ref()?
            .iter()
            .find(|entry| entry.id == id)?
            .pinned;
        Some((view.clone(), pinned))
    });
    let shown_inventory = state.navigator_saved_delete.inventory_revision();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if state.active != rendered_section
            || state.desktop_connection != rendered_connection
            || mounted_name(state, &id) != Some(shown_name.as_str())
            || super::saved_object_filter::blocks_keys(state)
        {
            return;
        }
        state.navigator_saved_delete.retire_focus_origin();
        let mut request = Request {
            section: state.active,
            connection: state.desktop_connection.clone(),
            id: id.clone(),
            shown_name: shown_name.clone(),
            point,
            query_session: rendered_query_session
                .filter(|generation| query_session(state, &id) == Some(*generation)),
            delete_live_scope: rendered_delete_scope.clone().filter(|scope| {
                super::saved_delete::scope(state, &id, &shown_name).as_ref() == Some(scope)
            }),
            filter_target: rendered_filter_target.clone().filter(|owner| {
                super::saved_object_filter::scope(state, &id, &shown_name).as_ref() == Some(owner)
            }),
            disconnect: rendered_disconnect
                .clone()
                .filter(|target| disconnect_target(state, &id).as_ref() == Some(target)),
            shown_rename: state.can_start_connection_rename(&id),
            shown_edit: state.can_edit_saved_connection(&id),
            shown_prefix_items: (false, false, false),
            lease: Rc::new(()),
            origin_key: origin_key.clone(),
            pinned: pinned.clone(),
            connection_open: false,
            manage_open: false,
            server_open: false,
            server_scope: rendered_server_scope
                .clone()
                .filter(|scope| native_monitor::scope(state, &id).as_ref() == Some(scope)),
            create_database_target: crate::native_admin_create::target(state, &id),
            create_user_target: crate::native_admin_create::target_for(
                state,
                &id,
                None,
                crate::native_admin_create::CREATE_USER,
            ),
            shown_inventory: Rc::clone(&shown_inventory),
        };
        request.shown_prefix_items = legacy_items(state, &request);
        // Only a newly admitted owner supersedes the older object menu.
        // This also makes any queued item or close callback lose its lease.
        state.navigator_table_structure_menu = None;
        state.navigator_connection_menu = Some(request);
    })
}

fn current(state: &AppState, request: &Request) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace)
        && state.active == request.section
        && state.desktop_connection == request.connection
        && mounted_name(state, &request.id) == Some(request.shown_name.as_str())
        && request.create_database_target
            == crate::native_admin_create::target(state, &request.id)
        && request.create_user_target
            == crate::native_admin_create::target_for(
                state,
                &request.id,
                None,
                crate::native_admin_create::CREATE_USER,
            )
        // Positional menu keys cannot be reused for other actions while
        // an older pointer or keyboard gesture still owns this opening.
        && request.shown_prefix_items == legacy_items(state, request)
}

fn query_is_current(state: &AppState, request: &Request) -> bool {
    request
        .query_session
        .is_some_and(|generation| query_session(state, &request.id) == Some(generation))
}

fn delete_is_current(state: &AppState, request: &Request) -> bool {
    request.delete_live_scope.is_some()
        && request.delete_live_scope
            == super::saved_delete::scope(state, &request.id, &request.shown_name)
        && super::saved_delete::available(state, &request.id, &request.shown_name)
}

fn filter_is_current(state: &AppState, request: &Request) -> bool {
    super::saved_object_filter::available(state)
        && request.filter_target.as_ref().is_some_and(|target| {
            super::saved_object_filter::scope(state, &request.id, &request.shown_name).as_ref()
                == Some(target)
        })
}

fn legacy_items(state: &AppState, request: &Request) -> (bool, bool, bool) {
    (
        query_is_current(state, request),
        delete_is_current(state, request),
        filter_is_current(state, request),
    )
}

pub(super) fn retire_changed_filter_prefix(state: &mut AppState) -> bool {
    if state
        .navigator_connection_menu
        .as_ref()
        .is_some_and(|request| request.shown_prefix_items != legacy_items(state, request))
    {
        state.navigator_connection_menu = None;
        return true;
    }
    false
}

fn consume(state: &mut AppState, lease: &Rc<()>) -> Option<Request> {
    if state
        .navigator_connection_menu
        .as_ref()
        .is_some_and(|menu| Rc::ptr_eq(&menu.lease, lease))
    {
        state.navigator_connection_menu.take()
    } else {
        None
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.navigator_connection_menu.as_ref() else {
        return;
    };
    if !current(state, request) {
        return;
    }
    let close_lease = request.lease.clone();
    let trigger = rune::el()
        .key(format!("{KEY}-trigger"))
        .size(0.0, 0.0)
        .a11y_hidden();
    let mut menu = context_menu::<AppState>(KEY, trigger, Some(request.point)).min_width(160.0);
    if let Some(target) = request.create_database_target.clone() {
        let create_lease = request.lease.clone();
        menu = menu
            .item(
                Item::new(t("common.createDatabase"))
                    .lead(
                        rune::el()
                            .key("navigator-create-database")
                            .size(0.0, 0.0)
                            .a11y_hidden(),
                    )
                    .on_select_tx(move |state, tx| {
                        let Some(request) = consume(state, &create_lease) else {
                            return;
                        };
                        if current(state, &request)
                            && request.create_database_target.as_ref() == Some(&target)
                        {
                            crate::native_admin_create::open(
                                state,
                                target.clone(),
                                crate::native_admin_create::CREATE_DATABASE,
                                None,
                                request.origin_key,
                                tx.by_keys() || tx.focus_visible(),
                            );
                        }
                    }),
            )
            .separator();
    }
    if let Some(target) = request.create_user_target.clone() {
        let create_lease = request.lease.clone();
        menu = menu
            .item(
                Item::new(t("common.createUser"))
                    .lead(
                        rune::el()
                            .key("navigator-create-user")
                            .size(0.0, 0.0)
                            .a11y_hidden(),
                    )
                    .on_select_tx(move |state, tx| {
                        let Some(request) = consume(state, &create_lease) else {
                            return;
                        };
                        if current(state, &request)
                            && request.create_user_target.as_ref() == Some(&target)
                        {
                            crate::native_create_user::open(
                                state,
                                target.clone(),
                                request.origin_key,
                                tx.by_keys() || tx.focus_visible(),
                            );
                        }
                    }),
            )
            .separator();
    }
    if query_is_current(state, request) {
        let query_lease = request.lease.clone();
        menu = menu
            .item(Item::new(t("common.newQuery")).on_select(move |state| {
                let Some(request) = consume(state, &query_lease) else {
                    return;
                };
                if !current(state, &request) || !query_is_current(state, &request) {
                    return;
                }
                if state.new_query_in_current_database() {
                    state.sql.focus();
                }
            }))
            .separator();
    }
    if delete_is_current(state, request) {
        let delete_lease = request.lease.clone();
        menu = menu
            .item(
                Item::new(t("common.delete")).on_select_tx(move |state, tx| {
                    let Some(request) = consume(state, &delete_lease) else {
                        return;
                    };
                    if current(state, &request) && delete_is_current(state, &request) {
                        super::saved_delete::start(
                            state,
                            &request.id,
                            &request.shown_name,
                            request.origin_key,
                            tx.by_keys() || tx.focus_visible(),
                            request.shown_inventory,
                        );
                    }
                }),
            )
            .separator();
    }
    let show_filter = filter_is_current(state, request);
    let show_edit = request.shown_edit && state.can_edit_saved_connection(&request.id);
    menu = if show_filter || show_edit {
        menu.item(connection_menu(request, show_filter, show_edit))
    } else {
        menu.item(copy_name(request))
    };
    if let Some(owner) = request
        .server_scope
        .as_ref()
        .filter(|owner| native_monitor::scope(state, &request.id).as_ref() == Some(*owner))
    {
        menu = menu.separator().item(server_menu(request, owner));
    }
    if let Some(target) = request
        .disconnect
        .as_ref()
        .filter(|target| disconnect_target(state, &request.id).as_ref() == Some(*target))
    {
        let target = target.clone();
        let disconnect_lease = request.lease.clone();
        menu = menu.separator().item(
            Item::new(t("main.ctx.disconnect"))
                .lead(
                    rune::icon(&crate::icons::ICON_X, 14.0)
                        .key("navigator-disconnect")
                        .a11y_hidden(),
                )
                .on_select(move |state| {
                    let Some(request) = consume(state, &disconnect_lease) else {
                        return;
                    };
                    if !current(state, &request)
                        || disconnect_target(state, &request.id).as_ref() != Some(&target)
                    {
                        return;
                    }
                    if target.native_close {
                        state.navigator_sql_disconnect(target.native_owner.clone());
                    } else {
                        state.disconnect();
                    }
                }),
        );
    }
    if let Some((snapshot, pinned)) = &request.pinned {
        menu = menu
            .separator()
            .item(manage_menu(request, snapshot, *pinned));
    }
    if request.shown_rename && state.can_start_connection_rename(&request.id) {
        let rename_lease = request.lease.clone();
        menu = menu.separator().item(
            Item::new(t("navigator.connection.rename"))
                .lead(
                    rune::icon(&crate::icons::ICON_PENCIL, 14.0)
                        .key("navigator-rename-connection")
                        .a11y_hidden(),
                )
                .on_select(move |state| {
                    let Some(request) = consume(state, &rename_lease) else {
                        return;
                    };
                    if current(state, &request)
                        && Rc::ptr_eq(
                            &request.shown_inventory,
                            &state.navigator_saved_delete.inventory_revision(),
                        )
                    {
                        state.start_connection_rename(&request.id);
                    }
                }),
        );
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    if crate::views::native_transfer::supports_sync_source(state, &request.id) {
        let lease = request.lease.clone();
        menu = menu.separator().item(
            Item::new(t("common.dataSync"))
                .lead(
                    rune::el()
                        .key("navigator-data-sync")
                        .size(0.0, 0.0)
                        .a11y_hidden(),
                )
                .on_select_tx(move |state, tx| {
                    let Some(request) = consume(state, &lease) else {
                        return;
                    };
                    if current(state, &request)
                        && Rc::ptr_eq(
                            &request.shown_inventory,
                            &state.navigator_saved_delete.inventory_revision(),
                        )
                        && crate::views::native_transfer::supports_sync_source(state, &request.id)
                    {
                        crate::app::native_sync_window::open_sync_for_connection(
                            state, tx, request.id,
                        );
                    }
                }),
        );
    }
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close_lease);
        })
        .build(kit(dark), layer);
}

fn copy_name(request: &Request) -> Item<AppState> {
    let lease = request.lease.clone();
    Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
        let Some(request) = consume(state, &lease) else {
            return;
        };
        if current(state, &request) {
            tx.copy(request.shown_name);
        }
    })
}

fn connection_menu(request: &Request, show_filter: bool, show_edit: bool) -> Item<AppState> {
    let filter_lease = request.lease.clone();
    let filter = Item::new(t("common.objectFilter")).on_select_tx(move |state, tx| {
        let Some(request) = consume(state, &filter_lease) else {
            return;
        };
        if !current(state, &request) {
            return;
        }
        let Some(target) = request.filter_target else {
            return;
        };
        let focus = super::saved_object_filter::FocusOrigin {
            row: request.origin_key,
            ring: tx.by_keys() || tx.focus_visible(),
        };
        super::saved_object_filter::start(state, target, request.shown_inventory, focus);
    });
    let mut entries = vec![Entry::item(copy_name(request))];
    if show_filter {
        entries.push(Entry::item(filter));
    }
    if show_edit {
        let lease = request.lease.clone();
        let edit = Item::new(t("common.editConnection"))
            .lead(
                rune::el()
                    .key("navigator-edit-connection")
                    .size(0.0, 0.0)
                    .a11y_hidden(),
            )
            .on_select_tx(move |state, tx| {
                let Some(request) = consume(state, &lease) else {
                    return;
                };
                if current(state, &request)
                    && Rc::ptr_eq(
                        &request.shown_inventory,
                        &state.navigator_saved_delete.inventory_revision(),
                    )
                {
                    state.open_saved_connection_edit(request.id, request.origin_key, tx);
                }
            });
        entries.push(Entry::item(edit));
    }
    let lease = request.lease.clone();
    Item::new(t("main.ctx.connection"))
        .lead(
            rune::el()
                .key("navigator-connection-submenu")
                .size(0.0, 0.0)
                .a11y_hidden(),
        )
        .submenu(entries, request.connection_open)
        .on_submenu_change(move |state, open| {
            if let Some(request) = state
                .navigator_connection_menu
                .as_mut()
                .filter(|request| Rc::ptr_eq(&request.lease, &lease))
            {
                request.connection_open = open;
                if open {
                    request.server_open = false;
                    request.manage_open = false;
                }
            }
        })
}

fn server_menu(
    request: &Request,
    owner: &datazen_ui_api::native_navigator_objects::Attachment,
) -> Item<AppState> {
    let entries = [
        (
            MonitorKind::Processes,
            "common.processList",
            "navigator-process-list",
        ),
        (
            MonitorKind::Status,
            "common.serverStatus",
            "navigator-server-status",
        ),
    ]
    .into_iter()
    .filter(|(kind, _, _)| kind.supported(owner))
    .map(|(kind, label, key)| {
        let lease = request.lease.clone();
        let owner = owner.clone();
        Entry::item(
            Item::new(t(label))
                .lead(rune::el().key(key).size(0.0, 0.0).a11y_hidden())
                .on_select(move |state| {
                    let Some(request) = consume(state, &lease) else {
                        return;
                    };
                    // Rune closes the submenu before invoking the selected leaf.
                    if current(state, &request) {
                        native_monitor::open(state, &owner, &request.shown_name, kind);
                    }
                }),
        )
    })
    .collect();
    let lease = request.lease.clone();
    Item::new(t("main.ctx.server"))
        .lead(
            rune::el()
                .key("navigator-server-submenu")
                .size(0.0, 0.0)
                .a11y_hidden(),
        )
        .submenu(entries, request.server_open)
        .on_submenu_change(move |state, open| {
            if let Some(request) = state
                .navigator_connection_menu
                .as_mut()
                .filter(|request| Rc::ptr_eq(&request.lease, &lease))
            {
                request.server_open = open;
                if open {
                    request.connection_open = false;
                    request.manage_open = false;
                }
            }
        })
}

enum ManageAction {
    Pin,
    Move(Option<String>),
}

fn apply_manage(state: &mut AppState, lease: &Rc<()>, action: &ManageAction) {
    let Some(request) = consume(state, lease) else {
        return;
    };
    // The submenu closes before the selected leaf runs. The lease still owns this action.
    if !current(state, &request)
        || !Rc::ptr_eq(
            &request.shown_inventory,
            &state.navigator_saved_delete.inventory_revision(),
        )
    {
        return;
    }
    let Some((snapshot, pinned)) = request.pinned else {
        return;
    };
    let id = request.id;
    let edit = match action {
        ManageAction::Pin => NativeNavigatorEdit::Pin {
            id,
            pinned: !pinned,
        },
        ManageAction::Move(group) => NativeNavigatorEdit::Move {
            id,
            group: group.clone(),
            ordered_ids: None,
        },
    };
    crate::views::navigator::order_live::apply(state, &snapshot, &edit);
}

fn manage_menu(request: &Request, snapshot: &NativeFolderView, pinned: bool) -> Item<AppState> {
    use crate::views::navigator::build_flat_rows::deps::groups::format_group_label;
    let (label, icon, key) = if pinned {
        (
            "main.ctx.unpinConnection",
            &crate::icons::ICON_PIN_OFF,
            "navigator-unpin-connection",
        )
    } else {
        (
            "main.ctx.pinConnection",
            &crate::icons::ICON_PIN,
            "navigator-pin-connection",
        )
    };
    let lease = request.lease.clone();
    let pin = Item::new(t(label))
        .lead(rune::icon(icon, 14.0).key(key).a11y_hidden())
        .on_select(move |state| apply_manage(state, &lease, &ManageAction::Pin));
    let mut children = vec![Entry::item(pin)];
    let group = snapshot
        .memberships
        .iter()
        .find(|(id, _)| *id == request.id)
        .map(|(_, group)| group.as_str());
    for target in snapshot
        .names
        .iter()
        .filter(|target| Some(target.as_str()) != group)
    {
        let action = ManageAction::Move(Some(target.clone()));
        let lease = request.lease.clone();
        children.push(Entry::item(
            Item::new(format_group_label(target))
                .on_select(move |state| apply_manage(state, &lease, &action)),
        ));
    }
    if group.is_some() {
        let lease = request.lease.clone();
        children.push(Entry::item(
            Item::new(t("main.ctx.removeFromGroup"))
                .on_select(move |state| apply_manage(state, &lease, &ManageAction::Move(None))),
        ));
    }
    if children.len() > 1 {
        children.insert(1, Entry::separator());
    }
    let manage_lease = request.lease.clone();
    Item::new(t("main.ctx.organize"))
        .lead(
            rune::icon(&crate::icons::ICON_SETTINGS, 14.0)
                .key("navigator-manage-connection")
                .a11y_hidden(),
        )
        .submenu(children, request.manage_open)
        .on_submenu_change(move |state, open| {
            if let Some(request) = state
                .navigator_connection_menu
                .as_mut()
                .filter(|r| Rc::ptr_eq(&r.lease, &manage_lease))
            {
                request.manage_open = open;
                if open {
                    request.connection_open = false;
                    request.server_open = false;
                }
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_lookup_never_uses_a_duplicate_id_or_another_metadata_field() {
        let profile = |id: &str, name: &str| ConnectionProfile {
            id: id.into(),
            name: name.into(),
            engine: "sqlite".into(),
            host: Some("not-a-name".into()),
        };
        let rows = [profile("first", "same"), profile("target", "same")];
        assert_eq!(name_for_id(&rows, "target"), Some("same"));
        assert_eq!(name_for_id(&rows[..1], "target"), None);
        let changed = [profile("first", "same"), profile("target", "新的名称")];
        assert_eq!(name_for_id(&changed, "target"), Some("新的名称"));
        let ambiguous = [profile("target", "one"), profile("target", "two")];
        assert_eq!(name_for_id(&ambiguous, "target"), None);
    }

    #[test]
    fn old_actions_cannot_consume_a_new_opening_for_the_same_profile() {
        let mut state = AppState::default();
        let request = || Request {
            section: Section::Connections,
            connection: None,
            id: "same".into(),
            shown_name: "one".into(),
            point: PointerPress { x: 1., y: 1. },
            query_session: None,
            delete_live_scope: None,
            filter_target: None,
            disconnect: None,
            shown_rename: false,
            shown_edit: false,
            shown_prefix_items: (false, false, false),
            lease: Rc::new(()),
            origin_key: "nav-conn-same".into(),
            pinned: None,
            connection_open: false,
            manage_open: false,
            server_open: false,
            server_scope: None,
            create_database_target: None,
            create_user_target: None,
            shown_inventory: Rc::new(()),
        };
        let old = request();
        state.navigator_connection_menu = Some(request());
        assert!(consume(&mut state, &old.lease).is_none());
        assert!(state.navigator_connection_menu.is_some());
        state.select(Section::Workflows);
        assert!(state.navigator_connection_menu.is_none());
    }
}
