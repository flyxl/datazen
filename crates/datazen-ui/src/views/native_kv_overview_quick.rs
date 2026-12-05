//! Overview shortcuts open existing database views, without submitting any tool operation.
use super::{control, tools, AppState, KvWorkbench};
use rune::{col, row, text, tok::{self, type_}, El};

pub(super) fn view(state: &KvWorkbench, theme: tok::Theme) -> Option<El> {
    // Prefer the current database when still reported. A non-default cluster
    // database is never valid, even if present in a malformed inventory.
    let db = state.db_index.into_iter().chain(state.databases.iter().copied())
        .find(|db| (!state.cluster || *db == 0) && state.databases.contains(db))?;
    let (owner, generation) = state.tab_owner();
    let mut actions = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for (key, label, section, focus) in [
        ("native-kv-overview-browse", "Browse DB", None, "native-kv-pattern"),
        ("native-kv-overview-console", "Console", Some(tools::Section::Console), "native-kv-console-input"),
        ("native-kv-overview-pubsub", "Pub/Sub", Some(tools::Section::PubSub), "native-kv-channel"),
    ] {
        let owner = owner.to_owned();
        let open = move |s: &mut AppState, tx: &mut rune::Tx| {
            if open_view(s, &owner, generation, db, section) {
                tx.focus(focus, tx.by_keys());
            }
        };
        actions = actions.child(crate::ui::dialog::focused_enter(
            control(key, label, theme).on_press_tx(open.clone()), key.to_owned(), open,
        ));
    }
    // Opening the existing ZIP controls is navigation only. The real controls
    // independently guard selection, write access and explicit chooser entry.
    let open_zip = {
        let owner = owner.to_owned();
        move |s: &mut AppState, tx: &mut rune::Tx| {
            if open_view(s, &owner, generation, db, Some(tools::Section::All)) {
                tx.focus(tools::ZIP_HEADING, tx.by_keys());
                tx.scroll_center_in_instant(tools::ALL_SCROLL, tools::ZIP_HEADING);
            }
        }
    };
    let zip_key = "native-kv-overview-zip";
    actions = actions.child(crate::ui::dialog::focused_enter(
        control(zip_key, "Redis ZIP tools", theme).on_press_tx(open_zip.clone()),
        zip_key.to_owned(), open_zip,
    ));
    Some(col().w_full().min_w(0.0).gap(4.0)
        .child(text("Quick actions").font(type_::LABEL).color(theme.text_secondary))
        .child(actions.children(super::super::typed_create::overview_launcher(state, theme))))
}

fn open_view(
    app: &mut AppState, owner: &str, generation: u32, db: u32, section: Option<tools::Section>,
) -> bool {
    if app.active != crate::types::Section::Workspace || app.connect_loading.is_some()
        || app.desktop_connection.as_deref() != Some(owner)
        || app.navigator_value_search_session_generation != Some(generation)
        || !app.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == (owner, generation) && vm.overview_visible
                && (!vm.cluster || db == 0) && vm.databases.contains(&db)
        })
    {
        return false;
    }
    app.kv_choose_db(db);
    if !app.native_kv.as_ref().is_some_and(|vm| {
        vm.tab_owner() == (owner, generation) && !vm.overview_visible
            && vm.database_tabs().any(|(index, _, active)| index == db && active)
    }) {
        return false;
    }
    app.kv_show_tools(section)
}
