use std::rc::Rc;

use datazen_ui_api::{Catalog, NativeRelationKind};
use rune::{El, TextEdit};

use crate::{AppState, Section};

mod index;
mod view;
use index::{Relation, SearchIndex};

pub(crate) const OPEN_KEY: &str = "navigator-native-object-search";

#[derive(Debug, Eq, PartialEq)]
struct Scope {
    connection: String,
    generation: u32,
}

#[derive(Default)]
pub(crate) struct SearchState {
    scope: Option<Rc<Scope>>,
    epoch: u64,
    query: TextEdit,
    index: SearchIndex,
}

fn unique_open_target(catalog: &Catalog, result: Relation<'_>) -> bool {
    let mut matches = catalog.databases.iter().flat_map(|database| {
        database.schemas.iter().flat_map(move |schema| {
            schema
                .tables
                .iter()
                .map(|name| (name, NativeRelationKind::Table))
                .chain(
                    schema
                        .views
                        .iter()
                        .map(|name| (name, NativeRelationKind::View)),
                )
                .filter(move |(name, _)| name.as_str() == result.name)
                .map(move |(_, kind)| (database.name.as_str(), schema.name.as_str(), kind))
        })
    });
    matches.next().is_some_and(|(database, schema, kind)| {
        result.database == database && result.schema == schema && result.kind == kind
    }) && matches.next().is_none()
}

impl AppState {
    fn native_object_search_scope(&self) -> Option<(&str, u32)> {
        if !matches!(self.active, Section::Connections | Section::Workspace)
            || self.connection.connect_loading.is_some()
            || self.connection.desktop_catalog.is_none()
            || self.connection.native_kv.is_some()
            || (self.tabs.selected_table().is_some()
                && (self.table.active.grid.editing || self.table.active.grid.dirty_cells() != 0))
        {
            return None;
        }
        self.connection.session_scope()
    }

    pub(crate) fn native_object_search_is_available(&self) -> bool {
        self.native_object_search_scope().is_some()
    }

    pub(crate) fn native_object_search_is_current(&self) -> bool {
        self.connection.native_object_search
            .scope
            .as_ref()
            .is_some_and(|scope| {
                self.native_object_search_scope()
                    == Some((scope.connection.as_str(), scope.generation))
            })
    }

    pub(crate) fn open_native_object_search(&mut self) {
        let Some((connection, generation)) = self.native_object_search_scope() else {
            return;
        };
        let Some(catalog) = self.connection.desktop_catalog.as_ref() else {
            return;
        };
        let index = SearchIndex::capture(catalog, self.desktop_profile(connection));
        let scope = Rc::new(Scope {
            connection: connection.to_owned(),
            generation,
        });
        self.close_navigator_value_search();
        self.connection.native_object_search.epoch = self.connection.native_object_search.epoch.wrapping_add(1);
        self.connection.native_object_search.scope = Some(scope);
        self.connection.native_object_search.query = TextEdit::default();
        self.connection.native_object_search.query.focused = true;
        self.connection.native_object_search.index = index;
    }

    pub(crate) fn close_native_object_search(&mut self) {
        if self.connection.native_object_search.scope.take().is_some() {
            self.connection.native_object_search.query = TextEdit::default();
            self.connection.native_object_search.index = SearchIndex::default();
        }
    }

    fn native_object_search_owns(&self, epoch: u64, scope: &Scope) -> bool {
        epoch == self.connection.native_object_search.epoch
            && self.connection.native_object_search.scope.as_deref() == Some(scope)
            && self.native_object_search_is_current()
    }

    fn open_native_object_search_result(&mut self, epoch: u64, scope: &Scope, position: usize) {
        if !self.native_object_search_owns(epoch, scope) {
            return;
        }
        let Some(result) = self.connection.native_object_search.index.relation(position) else {
            return;
        };
        if !self
            .connection.desktop_catalog
            .as_ref()
            .is_some_and(|catalog| unique_open_target(catalog, result))
        {
            return;
        }
        let name = result.name.to_owned();
        if self.open_table_tab(&name).is_some() {
            self.close_native_object_search();
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if state.native_object_search_is_current() {
        if let Some(scope) = &state.connection.native_object_search.scope {
            view::build(&state.connection.native_object_search, scope, dark, layer);
        }
    }
}

#[cfg(test)]
#[path = "native_object_search_tests.rs"]
mod tests;
