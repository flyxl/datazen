//! Scoped New Query and read-only Copy Name for Native connection rows.
use std::rc::Rc;
use datazen_ui_api::ConnectionProfile;
use rune::{El, PointerPress};
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::kit::kit;
use crate::ui::menu::{context_menu, Item};

const KEY: &str = "navigator-connection-context";

pub(crate) struct Request {
    section: Section,
    connection: Option<String>,
    id: String,
    shown_name: String,
    point: PointerPress,
    query_session: Option<u32>,
    delete_live_scope: Option<Option<datazen_ui_api::native_sql_close::Owner>>,
    filter_live: Option<datazen_ui_api::native_sql_close::Owner>,
    filter_legacy_items: Option<(bool, bool)>,
    lease: Rc<()>,
    from_recent: bool,
    shown_inventory: Rc<()>,
}

fn name_for_id<'a>(profiles: &'a [ConnectionProfile], id: &str) -> Option<&'a str> {
    if id.is_empty() { return None; }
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
    if !state.has_query_shortcut_context() || state.desktop_catalog.is_none()
        || state.desktop_connection.as_deref() != Some(id)
        || state.connect_loading.is_some() || state.running_close_request.is_some()
        || state.connection_dialog_open || state.import_dialog_open
        || state.query_database_picker_tab.is_some()
        || state.native_object_search_is_current() || state.navigator_value_search_is_current()
        || state.active_cell_preview().is_some() || state.sql.composition().is_some()
    {
        return None;
    }
    let profile = state.desktop_connections.as_deref()?.iter().find(|profile| profile.id == id)?;
    if !profile.engine.eq_ignore_ascii_case("postgresql") && !profile.engine.eq_ignore_ascii_case("sqlite") {
        return None;
    }
    state.navigator_value_search_session_generation
}

pub(super) fn bind(row: El, state: &AppState, rendered: &ConnectionProfile, from_recent: bool) -> El {
    if mounted_name(state, &rendered.id) != Some(rendered.name.as_str()) {
        return row;
    }
    let rendered_section = state.active;
    let rendered_connection = state.desktop_connection.clone();
    let id = rendered.id.clone();
    let shown_name = rendered.name.clone();
    let rendered_query_session = query_session(state, &id);
    let rendered_delete_scope = super::saved_delete::scope(state, &id, &shown_name);
    let rendered_filter_live = super::saved_object_filter::scope(state, &id, &shown_name);
    let shown_inventory = state.navigator_saved_delete.inventory_revision();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if state.active != rendered_section || state.desktop_connection != rendered_connection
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
            query_session: rendered_query_session.filter(|generation| query_session(state, &id) == Some(*generation)),
            delete_live_scope: rendered_delete_scope.clone().filter(|scope|
                super::saved_delete::scope(state, &id, &shown_name).as_ref() == Some(scope)),
            filter_live: rendered_filter_live.clone().filter(|owner|
                super::saved_object_filter::scope(state, &id, &shown_name).as_ref() == Some(owner)),
            filter_legacy_items: None,
            lease: Rc::new(()),
            from_recent,
            shown_inventory: Rc::clone(&shown_inventory),
        };
        if request.filter_live.is_some() {
            request.filter_legacy_items = Some(legacy_items(state, &request));
        }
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
        // Rune's pinned context-menu kit assigns positional item keys. If
        // an older conditional prefix changes, do not remount an Object
        // Filter opening under a different item identity.
        && request.filter_legacy_items.is_none_or(|shown| shown == legacy_items(state, request))
}

fn query_is_current(state: &AppState, request: &Request) -> bool {
    request.query_session.is_some_and(|generation| query_session(state, &request.id) == Some(generation))
}

fn delete_is_current(state: &AppState, request: &Request) -> bool {
    request.delete_live_scope.is_some()
        && request.delete_live_scope == super::saved_delete::scope(state, &request.id, &request.shown_name)
        && super::saved_delete::available(state, &request.id, &request.shown_name)
}

fn legacy_items(state: &AppState, request: &Request) -> (bool, bool) {
    (query_is_current(state, request), delete_is_current(state, request))
}

pub(super) fn retire_changed_filter_prefix(state: &mut AppState) -> bool {
    if state.navigator_connection_menu.as_ref().is_some_and(|request|
        request.filter_legacy_items.is_some_and(|shown| shown != legacy_items(state, request)))
    {
        state.navigator_connection_menu = None;
        return true;
    }
    false
}

fn consume(state: &mut AppState, lease: &Rc<()>) -> Option<Request> {
    if state.navigator_connection_menu.as_ref().is_some_and(|menu| Rc::ptr_eq(&menu.lease, lease)) {
        state.navigator_connection_menu.take()
    } else {
        None
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(request) = state.navigator_connection_menu.as_ref() else { return };
    if !current(state, request) { return; }
    let select_lease = request.lease.clone();
    let close_lease = request.lease.clone();
    let trigger = rune::el().key(format!("{KEY}-trigger")).size(0.0, 0.0).a11y_hidden();
    let mut menu = context_menu::<AppState>(KEY, trigger, Some(request.point)).min_width(160.0);
    if query_is_current(state, request) {
        let query_lease = request.lease.clone();
        menu = menu.item(Item::new(t("common.newQuery")).on_select(move |state| {
            let Some(request) = consume(state, &query_lease) else { return };
            if !current(state, &request)
                || !query_is_current(state, &request)
            {
                return;
            }
            if state.new_query_in_current_database() {
                state.sql.focus();
            }
        })).separator();
    }
    if delete_is_current(state, request) {
        let delete_lease = request.lease.clone();
        menu = menu.item(Item::new(t("common.delete")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &delete_lease) else { return };
            if current(state, &request) && delete_is_current(state, &request) {
                let prefix = if request.from_recent { "nav-conn-recent-" } else { "nav-conn-" };
                super::saved_delete::start(state, &request.id, &request.shown_name, format!("{prefix}{}", request.id),
                    tx.by_keys() || tx.focus_visible(), request.shown_inventory);
            }
        })).separator();
    }
    menu = menu.item(Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
        let Some(request) = consume(state, &select_lease) else { return };
        if !current(state, &request) { return; }
        tx.copy(request.shown_name);
    }));
    if super::saved_object_filter::available(state)
        && request.filter_live.as_ref().is_some_and(|owner|
            super::saved_object_filter::scope(state, &request.id, &request.shown_name).as_ref() == Some(owner))
    {
        let filter_lease = request.lease.clone();
        menu = menu.separator().item(Item::new(t("common.objectFilter")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &filter_lease) else { return; };
            if !current(state, &request) { return; }
            let Some(owner) = request.filter_live.as_ref() else { return; };
            let prefix = if request.from_recent { "nav-conn-recent-" } else { "nav-conn-" };
            let focus = super::saved_object_filter::FocusOrigin {
                row: format!("{prefix}{}", request.id),
                ring: tx.by_keys() || tx.focus_visible(),
            };
            super::saved_object_filter::start(state, &request.id, &request.shown_name,
                owner, request.shown_inventory, focus);
        }));
    }
    let _ = menu.on_close(move |state| { let _ = consume(state, &close_lease); })
        .build(kit(dark), layer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_lookup_never_uses_a_duplicate_id_or_another_metadata_field() {
        let profile = |id: &str, name: &str| ConnectionProfile {
            id: id.into(), name: name.into(), engine: "sqlite".into(), host: Some("not-a-name".into()),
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
        let request = || Request { section: Section::Connections, connection: None,
            id: "same".into(), shown_name: "one".into(), point: PointerPress {x: 1., y: 1.}, query_session: None, delete_live_scope: None, filter_live: None, filter_legacy_items: None, lease: Rc::new(()), from_recent: false, shown_inventory: Rc::new(()) };
        let old = request();
        state.navigator_connection_menu = Some(request());
        assert!(consume(&mut state, &old.lease).is_none());
        assert!(state.navigator_connection_menu.is_some());
        state.select(Section::Workflows);
        assert!(state.navigator_connection_menu.is_none());
    }
}
