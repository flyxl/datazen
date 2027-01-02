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
use rune::{El, PointerPress, Tx};
use std::{cell::OnceCell, rc::Rc};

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
    pinned: Option<(Rc<NativeFolderView>, bool)>,
    submenu: Option<Submenu>,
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
    if !state.connection_is_open(id) || !state.session_open() || state.connection.connect_loading.is_some() {
        return None;
    }
    let native_close = state.navigator_uses_native_sql_disconnect();
    let native_owner = native_close
        .then(|| state.desktop.native_sql_close_owner())
        .flatten();
    Some(DisconnectTarget {
        generation: state.connection.navigator_value_search_session_generation,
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
    name_for_id(state.connection.desktop_connections.as_deref()?, id)
}

fn query_session(state: &AppState, id: &str) -> Option<u32> {
    if !state.has_query_shortcut_context()
        || state.connection.desktop_catalog.is_none()
        || state.connection.desktop_connection.as_deref() != Some(id)
        || state.connection.connect_loading.is_some()
        || state.shell.running_close_request.is_some()
        || state.connection.connection_dialog_open
        || state.connection.import_dialog_open
        || state.query.query_database_picker_tab.is_some()
        || state.native_object_search_is_current()
        || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some()
        || state.query.active_editor.sql.composition().is_some()
    {
        return None;
    }
    let profile = state.desktop_profile(id)?;
    state.desktop.native_editor_profile(&profile.engine)?;
    state.connection.navigator_value_search_session_generation
}

fn capture_pinned(
    view: &NativeFolderView,
    id: &str,
    folder_snapshot: &OnceCell<Rc<NativeFolderView>>,
) -> Option<(Rc<NativeFolderView>, bool)> {
    let pinned = view.navigator.as_ref()?.iter().find(|entry| entry.id == id)?.pinned;
    let snapshot = folder_snapshot.get_or_init(|| Rc::new(view.clone()));
    Some((Rc::clone(snapshot), pinned))
}

pub(crate) fn bind(
    row: El,
    state: &AppState,
    rendered: &ConnectionProfile,
    origin_key: String,
    folder_snapshot: &OnceCell<Rc<NativeFolderView>>,
) -> El {
    if mounted_name(state, &rendered.id) != Some(rendered.name.as_str()) {
        return row;
    }
    let rendered_section = state.active;
    let rendered_connection = state.connection.desktop_connection.clone();
    let id = rendered.id.clone();
    let shown_name = rendered.name.clone();
    let rendered_query_session = query_session(state, &id);
    let rendered_delete_scope = super::saved_delete::scope(state, &id, &shown_name);
    let rendered_disconnect = disconnect_target(state, &id);
    let rendered_server_scope = native_monitor::scope(state, &id);
    let rendered_filter_target = super::saved_object_filter::scope(state, &id, &shown_name);
    let pinned = state.connection.native_folders.view.as_ref()
        .and_then(|view| capture_pinned(view, &id, folder_snapshot));
    let shown_inventory = state.connection.navigator_saved_delete.inventory_revision();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if state.active != rendered_section
            || state.connection.desktop_connection != rendered_connection
            || mounted_name(state, &id) != Some(shown_name.as_str())
            || super::saved_object_filter::blocks_keys(state)
        {
            return;
        }
        state.connection.navigator_saved_delete.retire_focus_origin();
        let mut request = Request {
            section: state.active,
            connection: state.connection.desktop_connection.clone(),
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
            submenu: None,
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
        state.connection.navigator_table_structure_menu = None;
        state.connection.navigator_connection_menu = Some(request);
    })
}

fn current(state: &AppState, request: &Request) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace)
        && state.active == request.section
        && state.connection.desktop_connection == request.connection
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
        .connection.navigator_connection_menu
        .as_ref()
        .is_some_and(|request| request.shown_prefix_items != legacy_items(state, request))
    {
        state.connection.navigator_connection_menu = None;
        return true;
    }
    false
}

fn consume(state: &mut AppState, lease: &Rc<()>) -> Option<Request> {
    if state
        .connection.navigator_connection_menu
        .as_ref()
        .is_some_and(|menu| Rc::ptr_eq(&menu.lease, lease))
    {
        state.connection.navigator_connection_menu.take()
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Submenu {
    Connection,
    Server,
    Manage,
}

impl Request {
    fn action(
        &self,
        label: impl Into<String>,
        run: impl Fn(&mut AppState, Request, &mut Tx) + 'static,
    ) -> Item<AppState> {
        let lease = self.lease.clone();
        Item::new(label).on_select_tx(move |state, tx| {
            if let Some(request) = consume(state, &lease).filter(|r| current(state, r)) {
                run(state, request, tx);
            }
        })
    }

    fn same_inventory(&self, state: &AppState) -> bool {
        Rc::ptr_eq(
            &self.shown_inventory,
            &state.connection.navigator_saved_delete.inventory_revision(),
        )
    }

    fn submenu(
        &self,
        kind: Submenu,
        label: &str,
        lead: El,
        entries: Vec<Entry<AppState>>,
    ) -> Item<AppState> {
        let lease = self.lease.clone();
        Item::new(t(label))
            .lead(lead)
            .submenu(entries, self.submenu == Some(kind))
            .on_submenu_change(move |state: &mut AppState, open| {
                if let Some(request) = state
                    .connection.navigator_connection_menu
                    .as_mut()
                    .filter(|r| Rc::ptr_eq(&r.lease, &lease))
                {
                    request.set_submenu(kind, open);
                }
            })
    }

    fn set_submenu(&mut self, kind: Submenu, open: bool) {
        if open {
            self.submenu = Some(kind);
        } else if self.submenu == Some(kind) {
            self.submenu = None;
        }
    }
}

fn marker(key: impl Into<String>) -> El {
    rune::el().key(key.into()).size(0.0, 0.0).a11y_hidden()
}

fn glyph(icon: &'static rune::Icon, key: &str) -> El {
    rune::icon(icon, 14.0).key(key).a11y_hidden()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.connection.navigator_connection_menu.as_ref() else {
        return;
    };
    if !current(state, request) {
        return;
    }
    let close_lease = request.lease.clone();
    let trigger = marker(format!("{KEY}-trigger"));
    let mut menu = context_menu::<AppState>(KEY, trigger, Some(request.point)).min_width(160.0);
    if request.create_database_target.is_some() {
        let create = request.action(t("common.createDatabase"), |state, request, tx| {
            if let Some(target) = request.create_database_target {
                crate::native_admin_create::open(
                    state,
                    target,
                    crate::native_admin_create::CREATE_DATABASE,
                    None,
                    request.origin_key,
                    tx.by_keys() || tx.focus_visible(),
                );
            }
        });
        menu = menu
            .item(create.lead(marker("navigator-create-database")))
            .separator();
    }
    if request.create_user_target.is_some() {
        let create = request.action(t("common.createUser"), |state, request, tx| {
            if let Some(target) = request.create_user_target {
                crate::native_create_user::open(
                    state,
                    target,
                    request.origin_key,
                    tx.by_keys() || tx.focus_visible(),
                );
            }
        });
        menu = menu
            .item(create.lead(marker("navigator-create-user")))
            .separator();
    }
    if query_is_current(state, request) {
        let query = request.action(t("common.newQuery"), |state, request, _| {
            if query_is_current(state, &request) && state.new_query_in_current_database() {
                state.query.active_editor.sql.focus();
            }
        });
        menu = menu.item(query).separator();
    }
    if delete_is_current(state, request) {
        let delete = request.action(t("common.delete"), |state, request, tx| {
            if delete_is_current(state, &request) {
                super::saved_delete::start(
                    state,
                    &request.id,
                    &request.shown_name,
                    request.origin_key,
                    tx.by_keys() || tx.focus_visible(),
                    request.shown_inventory,
                );
            }
        });
        menu = menu.item(delete).separator();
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
    if request.disconnect.is_some() && disconnect_target(state, &request.id) == request.disconnect {
        let disconnect = request.action(t("main.ctx.disconnect"), |state, request, _| {
            let Some(target) = request.disconnect else {
                return;
            };
            if disconnect_target(state, &request.id).as_ref() != Some(&target) {
                return;
            }
            if target.native_close {
                state.navigator_sql_disconnect(target.native_owner);
            } else {
                state.disconnect();
            }
        });
        menu = menu
            .separator()
            .item(disconnect.lead(glyph(&crate::icons::ICON_X, "navigator-disconnect")));
    }
    if let Some((snapshot, pinned)) = &request.pinned {
        menu = menu
            .separator()
            .item(manage_menu(request, snapshot.as_ref(), *pinned));
    }
    if request.shown_rename && state.can_start_connection_rename(&request.id) {
        let rename = request.action(t("navigator.connection.rename"), |state, request, _| {
            if request.same_inventory(state) {
                state.start_connection_rename(&request.id);
            }
        });
        menu = menu.separator().item(rename.lead(glyph(
            &crate::icons::ICON_PENCIL,
            "navigator-rename-connection",
        )));
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    if crate::views::native_transfer::supports_sync_source(state, &request.id) {
        let sync = request.action(t("common.dataSync"), |state, request, tx| {
            if request.same_inventory(state)
                && crate::views::native_transfer::supports_sync_source(state, &request.id)
            {
                crate::app::native_sync_window::open_sync_for_connection(state, tx, request.id);
            }
        });
        menu = menu
            .separator()
            .item(sync.lead(marker("navigator-data-sync")));
    }
    let _ = menu
        .on_close(move |state| {
            let _ = consume(state, &close_lease);
        })
        .build(kit(dark), layer);
}

fn copy_name(request: &Request) -> Item<AppState> {
    request.action(t("common.copyName"), |_, request, tx| {
        tx.copy(request.shown_name)
    })
}

fn connection_menu(request: &Request, show_filter: bool, show_edit: bool) -> Item<AppState> {
    let mut entries = vec![Entry::item(copy_name(request))];
    if show_filter {
        let filter = request.action(t("common.objectFilter"), |state, request, tx| {
            let Some(target) = request.filter_target else {
                return;
            };
            let focus = super::saved_object_filter::FocusOrigin {
                row: request.origin_key,
                ring: tx.by_keys() || tx.focus_visible(),
            };
            super::saved_object_filter::start(state, target, request.shown_inventory, focus);
        });
        entries.push(Entry::item(filter));
    }
    if show_edit {
        let edit = request.action(t("common.editConnection"), |state, request, tx| {
            if request.same_inventory(state) {
                state.open_saved_connection_edit(request.id, request.origin_key, tx);
            }
        });
        entries.push(Entry::item(edit.lead(marker("navigator-edit-connection"))));
    }
    request.submenu(
        Submenu::Connection,
        "main.ctx.connection",
        marker("navigator-connection-submenu"),
        entries,
    )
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
        let owner = owner.clone();
        let action = request.action(t(label), move |state, request, _| {
            native_monitor::open(state, &owner, &request.shown_name, kind);
        });
        Entry::item(action.lead(marker(key)))
    })
    .collect();
    request.submenu(
        Submenu::Server,
        "main.ctx.server",
        marker("navigator-server-submenu"),
        entries,
    )
}

enum ManageAction {
    Pin,
    Move(Option<String>),
}

fn apply_manage(state: &mut AppState, request: Request, action: &ManageAction) {
    if !request.same_inventory(state) {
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
    crate::views::navigator::order_live::apply(state, snapshot.as_ref(), &edit);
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
    let manage = |label: String, action| {
        request.action(label, move |state, request, _| {
            apply_manage(state, request, &action)
        })
    };
    let pin = manage(t(label).into(), ManageAction::Pin).lead(glyph(icon, key));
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
        children.push(Entry::item(manage(
            format_group_label(target),
            ManageAction::Move(Some(target.clone())),
        )));
    }
    if group.is_some() {
        children.push(Entry::item(manage(
            t("main.ctx.removeFromGroup").into(),
            ManageAction::Move(None),
        )));
    }
    if children.len() > 1 {
        children.insert(1, Entry::separator());
    }
    request.submenu(
        Submenu::Manage,
        "main.ctx.organize",
        glyph(&crate::icons::ICON_SETTINGS, "navigator-manage-connection"),
        children,
    )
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
    fn pin_menu_snapshot_is_lazy_shared_per_render_and_retains_the_old_inventory() {
        use datazen_ui_api::native_connection_folders::NativeNavigatorEntry;

        let entry = |id: &str, pinned| NativeNavigatorEntry {
            id: id.into(),
            group: Some(" Team ".into()),
            pinned,
            last_connected_at: Some("2026-01-01T00:00:00Z".into()),
        };
        let mut view = NativeFolderView {
            names: vec![" Team ".into(), "empty".into()],
            deletable_names: vec!["empty".into()],
            memberships: vec![("a".into(), " Team ".into()), ("a".into(), "other".into())],
            navigator: None,
        };
        let snapshot = OnceCell::new();
        assert!(capture_pinned(&view, "a", &snapshot).is_none());
        assert!(snapshot.get().is_none());
        view.navigator = Some(vec![entry("a", true), entry("a", false), entry("b", false)]);
        assert!(capture_pinned(&view, "missing", &snapshot).is_none());
        assert!(snapshot.get().is_none());

        let (a, pinned) = capture_pinned(&view, "a", &snapshot).unwrap();
        let (duplicate, duplicate_pinned) = capture_pinned(&view, "a", &snapshot).unwrap();
        let (b, b_pinned) = capture_pinned(&view, "b", &snapshot).unwrap();
        assert!(pinned && duplicate_pinned);
        assert!(!b_pinned);
        assert!(Rc::ptr_eq(&a, &duplicate));
        assert!(Rc::ptr_eq(&a, &b));
        assert_eq!(a.as_ref(), &view);

        let old = view.clone();
        view.names.push("changed".into());
        view.navigator.as_mut().unwrap()[0].pinned = false;
        let next_render = OnceCell::new();
        let (new, now_pinned) = capture_pinned(&view, "a", &next_render).unwrap();
        assert!(!now_pinned);
        assert!(!Rc::ptr_eq(&a, &new));
        assert_eq!(a.as_ref(), &old);
        assert_eq!(new.as_ref(), &view);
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
            submenu: None,
            server_scope: None,
            create_database_target: None,
            create_user_target: None,
            shown_inventory: Rc::new(()),
        };
        let mut old = request();
        old.set_submenu(Submenu::Manage, true);
        old.set_submenu(Submenu::Connection, true);
        old.set_submenu(Submenu::Manage, false);
        assert!(old.submenu == Some(Submenu::Connection));
        old.set_submenu(Submenu::Connection, false);
        assert!(old.submenu.is_none());
        state.connection.navigator_connection_menu = Some(request());
        assert!(consume(&mut state, &old.lease).is_none());
        assert!(state.connection.navigator_connection_menu.is_some());
        state.select(Section::Workflows);
        assert!(state.connection.navigator_connection_menu.is_none());
    }
}
