//! Read-only Copy Name for the mounted Native connection navigator rows.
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
    lease: Rc<()>,
}

fn name_for_id<'a>(profiles: &'a [ConnectionProfile], id: &str) -> Option<&'a str> {
    if id.is_empty() { return None; }
    let mut matching = profiles.iter().filter(|profile| profile.id == id);
    let profile = matching.next()?;
    matching.next().is_none().then_some(profile.name.as_str())
}

fn mounted_name<'a>(state: &'a AppState, id: &str) -> Option<&'a str> {
    // Only the Native inventory already retained for rendering. Never ask
    // the adapter to reread a connection (legacy credential migration may
    // occur before an apparently redacted list is returned).
    name_for_id(state.desktop_connections.as_deref()?, id)
}

pub(super) fn bind(row: El, state: &AppState, rendered: &ConnectionProfile) -> El {
    if mounted_name(state, &rendered.id) != Some(rendered.name.as_str()) {
        return row;
    }
    let rendered_section = state.active;
    let rendered_connection = state.desktop_connection.clone();
    let id = rendered.id.clone();
    let shown_name = rendered.name.clone();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if state.active != rendered_section || state.desktop_connection != rendered_connection
            || mounted_name(state, &id) != Some(shown_name.as_str())
        {
            return;
        }
        state.navigator_connection_menu = Some(Request {
            section: state.active,
            connection: state.desktop_connection.clone(),
            id: id.clone(),
            shown_name: shown_name.clone(),
            point,
            lease: Rc::new(()),
        });
    })
}

fn current(state: &AppState, request: &Request) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace)
        && state.active == request.section
        && state.desktop_connection == request.connection
        && mounted_name(state, &request.id) == Some(request.shown_name.as_str())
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
    let _ = context_menu::<AppState>(KEY, trigger, Some(request.point))
        .min_width(160.0)
        .item(Item::new(t("common.copyName")).on_select_tx(move |state, tx| {
            let Some(request) = consume(state, &select_lease) else { return };
            if !current(state, &request) { return; }
            tx.copy(request.shown_name);
        }))
        .on_close(move |state| { let _ = consume(state, &close_lease); })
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
            id: "same".into(), shown_name: "one".into(), point: PointerPress {x: 1., y: 1.}, lease: Rc::new(()) };
        let old = request();
        state.navigator_connection_menu = Some(request());
        assert!(consume(&mut state, &old.lease).is_none());
        assert!(state.navigator_connection_menu.is_some());
        state.select(Section::Workflows);
        assert!(state.navigator_connection_menu.is_none());
    }
}
