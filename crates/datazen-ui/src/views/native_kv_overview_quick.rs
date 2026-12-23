//! Overview shortcuts open existing database views, without submitting any tool operation.
use super::{tools, AppState, KvWorkbench};
use rune::{col, row, text, tok, El};

pub(super) fn view(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> Option<El> {
    // Prefer the current database when still reported. A non-default cluster
    // database is never valid, even if present in a malformed inventory.
    let db = state
        .db_index
        .into_iter()
        .chain(state.databases.iter().copied())
        .find(|db| (!state.cluster || *db == 0) && state.databases.contains(db))?;
    let (owner, generation) = state.tab_owner();
    let mut actions = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for (key, label, icon, section, focus) in [
        (
            "native-kv-overview-browse",
            "Browse keys",
            &crate::icons::ICON_LAYERS,
            None,
            "native-kv-pattern",
        ),
        (
            "native-kv-overview-console",
            "Console",
            &crate::icons::ICON_TERMINAL,
            Some(tools::Section::Console),
            "native-kv-console-input",
        ),
        (
            "native-kv-overview-pubsub",
            "Publish / Subscribe",
            &crate::icons::ICON_ACTIVITY,
            Some(tools::Section::PubSub),
            "native-kv-channel",
        ),
    ] {
        let owner = owner.to_owned();
        let open = move |s: &mut AppState, tx: &mut rune::Tx| {
            if open_view(s, &owner, generation, db, section) {
                tx.focus(focus, tx.by_keys());
            }
        };
        actions = actions.child(crate::ui::dialog::focused_enter(
            super::super::overview_action::button(key, label, icon, theme, dark)
                .on_press_tx(open.clone()),
            key.to_owned(),
            open,
        ));
    }
    // Opening the existing import/export controls preserves the real chooser,
    // selection and write-access guards in the database tool panel.
    let open_import_export = {
        let owner = owner.to_owned();
        move |s: &mut AppState, tx: &mut rune::Tx| {
            if open_view(s, &owner, generation, db, Some(tools::Section::All)) {
                tx.focus(tools::ZIP_HEADING, tx.by_keys());
                tx.scroll_center_in_instant(tools::ALL_SCROLL, tools::ZIP_HEADING);
            }
        }
    };
    let import_export_key = "native-kv-overview-import-export";
    actions = actions.child(crate::ui::dialog::focused_enter(
        super::super::overview_action::button(
            import_export_key,
            "Import / Export",
            &crate::icons::ICON_DOWNLOAD,
            theme,
            dark,
        )
        .on_press_tx(open_import_export.clone()),
        import_export_key.to_owned(),
        open_import_export,
    ));
    Some(
        col()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .padding(10.0)
            .border_sides(
                [0.0, 0.0, 1.0, 0.0],
                crate::ui::kit::kit(dark).c.border_base,
            )
            .child(
                text("Quick actions")
                    .font(rune::TextStyle::new(11.0, 600.0).lh(14.0).tracking(0.45))
                    .text_case(rune::TextCase::Uppercase)
                    .color(theme.text_secondary),
            )
            .child(
                actions.children(super::super::typed_create::overview::overview_launcher(
                    state, theme, dark,
                )),
            ),
    )
}

fn open_view(
    app: &mut AppState,
    owner: &str,
    generation: u32,
    db: u32,
    section: Option<tools::Section>,
) -> bool {
    if app.active != crate::types::Section::Workspace
        || app.connect_loading.is_some()
        || app.desktop_connection.as_deref() != Some(owner)
        || app.navigator_value_search_session_generation != Some(generation)
        || !app.native_kv.as_ref().is_some_and(|vm| {
            vm.tab_owner() == (owner, generation)
                && vm.overview_visible
                && (!vm.cluster || db == 0)
                && vm.databases.contains(&db)
        })
    {
        return false;
    }
    app.kv_choose_db(db);
    if !app.native_kv.as_ref().is_some_and(|vm| {
        vm.tab_owner() == (owner, generation)
            && !vm.overview_visible
            && vm
                .database_tabs()
                .any(|(index, _, active)| index == db && active)
    }) {
        return false;
    }
    app.kv_show_tools(section)
}
