use std::rc::Rc;

use rune::{col, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    components::sql_code_block::{SqlCodeBlock, SqlCodeBlockState},
    i18n::t,
    icons::{ICON_CHECK, ICON_COPY},
    state_def::AppState,
    types::{Section, TableView},
    ui::{
        copyable::CopyableError,
        dialog::focused_enter,
        kit::kit,
        menu::{self, Item},
        spinner::{Spinner, SpinnerSize},
    },
    views::connection_workspace_home::{copy_home_row, home_row_copied},
};

pub(crate) fn view(state: &AppState, title: &str, dark: bool, layer: &mut Vec<El>) -> El {
    let k = kit(dark);
    let pane = col()
        .key("table-ddl-pane")
        .w_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0);
    let result = if state.selected_bound_view() {
        super::super::structure::bound_structure_result(state)
            .map(|result| result.as_ref().map_err(String::as_str))
    } else {
        match state.structures.get(title) {
            Some(entry) if entry.loading => None,
            Some(entry) => Some(entry.error.as_deref().map_or_else(
                || entry.data.as_ref().ok_or_else(|| t("ddl.loadFailed")),
                Err,
            )),
            None => Some(Err(t("ddl.loadFailed"))),
        }
    };
    let ddl = match result {
        None => {
            return pane.center().child(
                row()
                    .key("table-ddl-loading")
                    .center_y()
                    .gap(8.0)
                    .child(
                        Spinner::new("table-ddl-spinner")
                            .size(SpinnerSize::Xxl)
                            .build(dark),
                    )
                    .child(text(t("ddl.generating")).color(k.c.text_muted)),
            );
        }
        Some(Ok(structure)) if !structure.ddl.is_empty() => structure.ddl.as_str(),
        result => {
            let error = result
                .and_then(Result::err)
                .filter(|error| !error.is_empty())
                .unwrap_or_else(|| t("ddl.loadFailed"));
            return pane.center().padding(16.0).child(
                col()
                    .w_full()
                    .max_w(512.0)
                    .child(CopyableError::new("table-ddl-error", error).build::<AppState>(k)),
            );
        }
    };
    let tab = state.tabs.selected().map(|tab| tab.id);
    let generation = state.structure_generation;
    let owner = format!("table-ddl:{tab:?}:{generation}");
    let copied = home_row_copied(state, &owner);
    let label = if copied {
        t("common.copied")
    } else {
        t("common.copy")
    };
    let definition: Rc<str> = ddl.into();
    let copy = move |state: &mut AppState, tx: &mut Tx| {
        if state.active == Section::Workspace
            && state.table_view == TableView::Ddl
            && state.tabs.selected().map(|tab| tab.id) == tab
            && state.structure_generation == generation
        {
            copy_home_row(state, tx, &owner, &definition);
        }
    };
    let button = Button::new(label)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .icon(if copied { &ICON_CHECK } else { &ICON_COPY })
        .build(k)
        .key("table-ddl-copy")
        .h(28.0)
        .px(8.0)
        .shrink()
        .on_press_tx(copy.clone());
    let header = row()
        .key("table-ddl-header")
        .w_full()
        .h(52.0)
        .shrink()
        .px(16.0)
        .center_y()
        .gap(8.0)
        .child(
            text(title.to_owned())
                .key("table-ddl-title")
                .font(TextStyle::new(16.0, 600.0))
                .color(k.c.text_base)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text("· DDL")
                .key("table-ddl-kind")
                .font(TextStyle::new(14.0, 400.0))
                .color(k.c.text_muted)
                .shrink(),
        )
        .child(row().grow(1.0).min_w(0.0))
        .child(focused_enter(
            button,
            "table-ddl-copy".to_owned(),
            copy.clone(),
        ));
    let dialect = state
        .desktop_connection
        .as_deref()
        .and_then(|id| {
            state
                .desktop_connections
                .as_ref()?
                .iter()
                .find(|profile| profile.id == id)
        })
        .map_or("", |profile| profile.engine.as_str());
    let mut code = SqlCodeBlockState::new(ddl, dialect);
    code.set_syntax_preset(Some(state.sql_syntax_theme().id()));
    let viewport = SqlCodeBlock::<AppState>::new(&code).build(dark);
    if let Some((owner, point)) = state
        .table_ddl_context
        .filter(|(owner, _)| *owner == generation)
    {
        let copy = copy.clone();
        let close = move |state: &mut AppState| {
            if state
                .table_ddl_context
                .is_some_and(|(generation, _)| generation == owner)
            {
                state.table_ddl_context = None;
            }
        };
        let _ = menu::context_menu("table-ddl-context", rune::el(), Some(point))
            .item(Item::new(t("common.copy")).on_select_tx(copy))
            .on_close(close)
            .build(k, layer);
    }
    pane.child(header)
        .child(
            col()
                .key("table-ddl")
                .w_full()
                .min_w(0.0)
                .grow(1.0)
                .min_h(0.0)
                .fill(k.c.surface_base)
                .child(viewport),
        )
        .on_secondary_press(move |state: &mut AppState, point, _| {
            if state.active == Section::Workspace
                && state.table_view == TableView::Ddl
                && state.tabs.selected().map(|tab| tab.id) == tab
                && state.structure_generation == generation
            {
                state.table_ddl_context = Some((generation, point));
            }
        })
}
