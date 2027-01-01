//! One Rune catalog per workspace. Only unfinished databases need a status.
use datazen_ui_api::DatabaseNode;

use crate::state_def::AppState;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DeferredDatabase {
    Unloaded,
    Loading,
    Failed(String),
}

impl AppState {
    pub(crate) fn database_catalog_status(
        &self,
        connection: &str,
        database: &str,
    ) -> Option<&DeferredDatabase> {
        if self.desktop_connection.as_deref() != Some(connection) {
            return None;
        }
        self.deferred_db_catalogs.as_ref()?.get(database)
    }

    pub(crate) fn begin_database_catalog_view(&mut self, connection: &str, database: &str) -> bool {
        let Some(generation) = self.navigator_value_search_session_generation else {
            return false;
        };
        if self.connect_loading.is_some() || self.desktop_connection.as_deref() != Some(connection)
        {
            return false;
        }
        let Some(status) = self
            .deferred_db_catalogs
            .as_mut()
            .and_then(|pending| pending.get_mut(database))
        else {
            return false;
        };
        if matches!(status, DeferredDatabase::Loading)
            || !self
                .desktop
                .begin_database_catalog_view(connection, generation, database)
        {
            return false;
        }
        *status = DeferredDatabase::Loading;
        true
    }

    pub(super) fn finish_database_catalog_view(
        &mut self,
        connection: &str,
        generation: u32,
        database: String,
        result: Result<DatabaseNode, String>,
    ) {
        if self.navigator_value_search_session_generation != Some(generation)
            || self.database_catalog_status(connection, &database)
                != Some(&DeferredDatabase::Loading)
        {
            return;
        }
        let error =
            match result {
                Ok(node) if node.name == database => {
                    if let Some(previous) = self.desktop_catalog.as_mut().and_then(|catalog| {
                        catalog.databases.iter_mut().find(|db| db.name == database)
                    }) {
                        *previous = node;
                        if let Some(pending) = self.deferred_db_catalogs.as_mut() {
                            pending.remove(&database);
                        }
                        self.rebind_deferred_catalog_tabs(connection, generation, &database);
                        self.refresh_native_from_completion();
                        return;
                    }
                    "The selected database is no longer in this catalog.".into()
                }
                Ok(_) => "The server returned a different database catalog.".into(),
                Err(error) => error,
            };
        if self.selected_bound_table().is_some_and(|target| {
            target.connection == connection
                && target.database == database
                && target.session != generation
        }) {
            self.table_loading = None;
            self.table_read_error = Some(error.clone());
        }
        if let Some(pending) = self.deferred_db_catalogs.as_mut() {
            pending.insert(database, DeferredDatabase::Failed(error));
        }
    }
}
