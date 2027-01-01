//! Relational navigation. Both catalog sources share row identity, ordering
//! and schema expansion. Session catalogs have their own loading/error state.
use super::deps::categories::get_categories_for_driver;
use super::deps::object_filter::{
    filter_table_items, matches_table_name_filter, should_show_database, should_show_schema,
    ObjectFilterPrefs,
};
use super::helpers::{collapse_single_database_schema, is_database_open};
use super::inputs::TableType;
use super::{
    effective_expanded, group_by_schema, searched_row_levels, BuildFlatRowsParams,
    ConnectionSnapshot, DepthPair, DriverMeta, NavigatorRow, SchemaStateSnapshot, TableInfo,
    CONNECTION_CHILD_DEPTH, DATABASE_CHILD_DEPTH,
};

pub(super) struct Catalog<'a> {
    pub params: &'a BuildFlatRowsParams,
    pub connection: &'a ConnectionSnapshot,
    pub session: &'a str,
    pub meta: &'a DriverMeta,
    pub filter: &'a ObjectFilterPrefs,
    pub query: &'a str,
}

impl Catalog<'_> {
    fn matches(&self, name: &str) -> bool {
        self.query.is_empty() || name.to_lowercase().contains(self.query)
    }

    fn levels(&self, depth: usize) -> DepthPair {
        searched_row_levels(depth, CONNECTION_CHILD_DEPTH, !self.query.is_empty())
    }

    pub(super) fn append(
        &self,
        rows: &mut Vec<NavigatorRow>,
        state: &SchemaStateSnapshot,
        multi: bool,
    ) {
        if multi {
            for name in &state.databases {
                if !should_show_database(name, self.filter) {
                    continue;
                }
                let key = format!("{}::{name}", self.session);
                let tables = self
                    .params
                    .db_tables_map
                    .get(&key)
                    .map_or(&[][..], Vec::as_slice);
                if !self.matches(name) && !tables.iter().any(|t| self.matches(&t.name)) {
                    continue;
                }
                if self.database(rows, name, self.params.loading_dbs.contains(&key), true) {
                    let names;
                    let schemas = match self.params.db_schema_names.get(&key) {
                        Some(explicit) => explicit,
                        None => {
                            // An unnamed item can still advertise an empty schema.
                            names = tables
                                .iter()
                                .filter(|t| t.name.is_empty())
                                .filter_map(|t| t.schema.as_ref())
                                .filter(|s| !s.is_empty())
                                .cloned()
                                .collect();
                            &names
                        }
                    };
                    self.children(rows, name, tables, schemas, self.params.db_errors.get(&key));
                }
            }
        } else if let Some(name) = state
            .current_database
            .as_ref()
            .or(self.connection.database.as_ref())
            .filter(|s| !s.is_empty())
        {
            let key = format!("{}::{name}", self.session);
            let loading = self.params.loading_dbs.contains(&key)
                || (state.loading && state.tables.is_empty());
            if self.database(rows, name, loading, false) {
                let items: Vec<_> = state.tables.iter().chain(&state.views).cloned().collect();
                self.children(
                    rows,
                    name,
                    &items,
                    &state.schema_names,
                    self.params.db_errors.get(&key).or(state.error.as_ref()),
                );
            }
        }
    }

    /// Only search across multiple databases forces a database row open.
    /// This never changes the open-resource indicator.
    fn database(
        &self,
        rows: &mut Vec<NavigatorRow>,
        name: &str,
        loading: bool,
        multi: bool,
    ) -> bool {
        let id = &self.connection.id;
        let key = format!("{id}::{name}");
        let unloaded = !self.params.unloaded_dbs.is_empty()
            && self
                .params
                .unloaded_dbs
                .contains(&format!("{}::{name}", self.session));
        let expanded = !unloaded
            && effective_expanded(
                self.params.expanded_dbs.contains(&key),
                multi && !self.query.is_empty(),
            );
        rows.push(NavigatorRow::Db {
            depth_pair: self.levels(CONNECTION_CHILD_DEPTH),
            connection_id: id.clone(),
            db_session_id: self.session.to_owned(),
            db_name: name.to_owned(),
            expanded,
            loading,
            is_open: is_database_open(
                &self.params.expanded_dbs,
                &self.params.open_dbs,
                self.session,
                name,
                id,
            ),
        });
        if expanded && loading {
            rows.push(NavigatorRow::DbLoading {
                depth_pair: self.levels(DATABASE_CHILD_DEPTH),
                owner_key: format!("db:{key}"),
            });
        }
        expanded && !loading
    }

    fn children(
        &self,
        rows: &mut Vec<NavigatorRow>,
        db: &str,
        items: &[TableInfo],
        names: &[String],
        error: Option<&String>,
    ) {
        let id = &self.connection.id;
        // A cached result survives a failed refresh. A failed empty read is visible.
        if let Some(message) = error.filter(|_| items.is_empty()) {
            rows.push(NavigatorRow::DbError {
                depth_pair: self.levels(DATABASE_CHILD_DEPTH),
                owner_key: format!("db:{id}::{db}"),
                message: message.clone(),
            });
            return;
        }
        let Some(groups) = collapse_single_database_schema(group_by_schema(items, names), db)
        else {
            return self.categories(rows, db, None, items);
        };
        let mut schemas: Vec<_> = groups.into_iter().collect();
        schemas.sort_by_cached_key(|(name, _)| {
            (
                self.meta.default_schema.as_ref() != Some(name),
                name.to_lowercase(),
            )
        });
        for (schema, tables) in schemas {
            if !should_show_schema(&schema, self.filter) {
                continue;
            }
            let expanded = effective_expanded(
                self.params
                    .expanded_schemas
                    .contains(&format!("{id}::{db}::{schema}")),
                !self.query.is_empty(),
            );
            rows.push(NavigatorRow::Schema {
                depth_pair: self.levels(DATABASE_CHILD_DEPTH),
                connection_id: id.clone(),
                db_name: db.to_owned(),
                schema_name: schema.clone(),
                expanded,
            });
            if expanded {
                self.categories(rows, db, Some(&schema), &tables);
            }
        }
    }

    fn categories(
        &self,
        rows: &mut Vec<NavigatorRow>,
        db: &str,
        schema: Option<&str>,
        items: &[TableInfo],
    ) {
        let id = &self.connection.id;
        let depth = DATABASE_CHILD_DEPTH + usize::from(schema.is_some());
        let (tables, views): (Vec<_>, Vec<_>) = filter_table_items(items, self.filter)
            .into_iter()
            .filter(|t| !t.name.is_empty() && self.matches(&t.name))
            .partition(|t| matches!(t.table_type, TableType::Table | TableType::SystemTable));
        for category in get_categories_for_driver(Some(self.meta)) {
            let cat_id = category.id;
            let key = match schema {
                Some(s) => format!("{id}::{db}::{s}::{cat_id}"),
                None => format!("{id}::{db}::{cat_id}"),
            };
            let mut objects = Vec::new();
            let entries = match cat_id {
                "tables" => tables.as_slice(),
                "views" => views.as_slice(),
                _ => {
                    if self
                        .params
                        .native_object_databases
                        .as_ref()
                        .is_some_and(|set| !set.contains(db))
                    {
                        continue;
                    }
                    // Some drivers omit object schemas. Explicit owners must match.
                    objects = self
                        .params
                        .db_objects_map
                        .get(&key)
                        .into_iter()
                        .flatten()
                        .filter(|o| {
                            schema.is_none() || o.schema.is_none() || o.schema.as_deref() == schema
                        })
                        .filter(|o| self.matches(&o.name))
                        .collect();
                    &[]
                }
            };
            // The object badge counts matching objects before the leaf name filter.
            let count = entries.len() + objects.len();
            if !self.query.is_empty() && count == 0 {
                continue;
            }
            let expanded = effective_expanded(
                self.params.expanded_cats.contains(&key),
                !self.query.is_empty(),
            );
            rows.push(NavigatorRow::Category {
                depth_pair: self.levels(depth),
                key,
                db_name: db.to_owned(),
                cat_id,
                cat_label_key: category.label_key,
                count,
                expanded,
            });
            if !expanded {
                continue;
            }
            let depth_pair = self.levels(depth + 1);
            for item in entries {
                rows.push(NavigatorRow::Table {
                    depth_pair,
                    item: item.clone(),
                    cat_id,
                    is_selected: false,
                    connection_id: id.clone(),
                    db_session_id: self.session.to_owned(),
                    db_name: db.to_owned(),
                });
            }
            for obj in objects {
                if matches_table_name_filter(&obj.name, self.filter) {
                    rows.push(NavigatorRow::Object {
                        depth_pair,
                        obj: obj.clone(),
                        cat_id,
                        connection_id: id.clone(),
                        db_name: db.to_owned(),
                        schema_name: schema.map(str::to_owned),
                    });
                }
            }
        }
    }
}
