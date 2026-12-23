//! Shared live controls for the Table Data and View Data filter toolbar.
mod saved;
mod smart;

use crate::AppState;
use datazen_ui_api::{NamedViewScope, NativeStructureTarget};
use rune::{El, Tx};

#[derive(Clone, PartialEq, Eq)]
struct Owner {
    tab: u32,
    target: NativeStructureTarget,
}

impl Owner {
    fn current(state: &AppState) -> Option<Self> {
        let row = super::freeze::Owner::active_read_grid(state)?;
        let target = if let Some(bound) = state.selected_bound_table() {
            bound.clone()
        } else {
            let catalog = state.desktop_catalog.as_ref()?;
            let mut routes = catalog.databases.iter().flat_map(|db| {
                db.schemas.iter().filter_map(move |schema| {
                    schema
                        .tables
                        .iter()
                        .any(|name| name == row.table)
                        .then_some((&db.name, &schema.name))
                })
            });
            let (database, schema) = routes.next()?;
            if routes.next().is_some() {
                return None;
            }
            NativeStructureTarget {
                connection: row.connection.into(),
                session: row.session,
                database: database.clone(),
                schema: schema.clone(),
                table: row.table.into(),
            }
        };
        Some(Self {
            tab: row.tab,
            target,
        })
    }

    fn scope(&self) -> NamedViewScope {
        NamedViewScope {
            connection_id: self.target.connection.clone(),
            database: Some(self.target.database.clone()),
            schema: Some(self.target.schema.clone()),
            table: self.target.table.clone(),
        }
    }

    fn can_apply(&self, state: &AppState) -> bool {
        Owner::current(state).as_ref() == Some(self)
            && state.table_loading.is_none()
            && state.commit_loading.is_none()
            && state.grid.dirty_cells() == 0
            && !state.grid.is_editing()
            && state.active_cell_preview().is_none()
    }
}

#[derive(Default)]
pub(super) struct Toolbar {
    owner: Option<Owner>,
    saved: saved::Saved,
    smart: smart::Smart,
}

impl Toolbar {
    fn bind(state: &mut AppState, owner: &Owner) -> bool {
        if Owner::current(state).as_ref() != Some(owner) {
            return false;
        }
        if state.grid.toolbar.owner.as_ref() != Some(owner) {
            state.grid.toolbar = Self {
                owner: Some(owner.clone()),
                ..Default::default()
            };
        }
        true
    }
}

pub(super) fn controls(state: &AppState, dark: bool, layer: &mut Vec<El>) -> (Vec<El>, Option<El>) {
    let Some(owner) =
        Owner::current(state).filter(|_| state.desktop.supports_native_table_toolbar())
    else {
        return (Vec::new(), None);
    };
    let saved = saved::mount(state, &owner, dark, layer);
    let smart = smart::mount(state, &owner, dark);
    let narrow = rune::memo::layout_size("grid-filter").is_some_and(|[width, _]| width < 490.0);
    if narrow
        && state.grid.toolbar.owner.as_ref() == Some(&owner)
        && state.grid.toolbar.smart.expanded()
    {
        let k = crate::ui::kit::kit(dark);
        let composer = rune::row()
            .w_full()
            .min_w(0.0)
            .px(8.0)
            .py(2.0)
            .fill(k.c.surface_base)
            .child(smart);
        (vec![saved], Some(composer))
    } else {
        (vec![saved, smart], None)
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let next = Owner::current(state).filter(|_| state.desktop.supports_native_table_toolbar());
    if state.grid.toolbar.owner != next {
        state.grid.toolbar = Toolbar::default();
        if let Some(next) = next {
            state.grid.toolbar.owner = Some(next);
            state.refresh_native_ai_profiles();
        }
        return true;
    }
    let Some(owner) = next else {
        return false;
    };
    saved::poll(state, &owner, tx) | smart::poll(state, &owner, tx)
}
