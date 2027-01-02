use super::*;
impl AppState {
    pub(crate) fn native_foreign_key_filters(
        &self,
        key: &datazen_ui_api::ForeignKeySpec,
    ) -> Option<
        Result<
            (
                datazen_ui_api::NativeStructureTarget,
                bool,
                Vec<FilterCondition>,
            ),
            &'static str,
        >,
    > {
        let connection = self.connection.desktop_connection.as_deref()?;
        let profile = self
            .connection.desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == connection)?;
        if !matches!(profile.engine.as_str(), "sqlite" | "postgresql" | "mysql") {
            return None;
        }
        let result = (|| {
            let unavailable = "The referenced row cannot be matched from the current table page.";
            let tab = self.tabs.selected().ok_or(unavailable)?;
            let session = self
                .connection.navigator_value_search_session_generation
                .ok_or(unavailable)?;
            let bound = self.selected_bound_table();
            if self.active != crate::types::Section::Workspace
                || self.table.table_view != crate::types::TableView::Data
                || tab.kind != datazen_ui_api::TabKind::Table
                || tab.title != self.table.active.grid.table_label()
                || bound.is_some_and(|owner| !self.bound_structure_is_current(owner))
                || self.connection.connect_loading.is_some()
                || self.table.table_read_error.is_some()
                || self.table.table_loading.is_some()
                || self.table.active.grid.editing
                || self.table.active.grid.dirty_cells() != 0
                || !self.table.active.grid.has_page()
                || key.columns.is_empty()
                || key.columns.len() != key.target_columns.len()
            {
                return Err(unavailable);
            }
            let catalog = self.connection.desktop_catalog.as_ref().ok_or(unavailable)?;
            let (database, schema, table, scoped) = foreign_key_table(
                catalog,
                &profile.engine,
                &tab.title,
                bound,
                &key.target_table,
            )
            .ok_or("The referenced table is unavailable or ambiguous.")?;
            let filters = key
                .columns
                .iter()
                .zip(&key.target_columns)
                .map(|(source, target)| {
                    let column = (0..self.table.active.grid.cols)
                        .find(|column| self.table.active.grid.column_name(*column) == Some(source.as_str()))
                        .ok_or(unavailable)?;
                    let value = foreign_key_value(&self.table.active.grid, self.table.active.grid.focus().0, column)
                        .ok_or("The foreign key contains a NULL, edited, or unsupported value.")?;
                    Ok(FilterCondition {
                        column: target.clone(),
                        operator: FilterOperator::Eq,
                        value: Some(value),
                        connector: Some(FilterConnector::And),
                    })
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            Ok((
                datazen_ui_api::NativeStructureTarget {
                    connection: connection.to_owned(),
                    session,
                    database: database.to_owned(),
                    schema: schema.to_owned(),
                    table: table.to_owned(),
                },
                scoped,
                filters,
            ))
        })();
        Some(result)
    }
}
fn foreign_key_table<'a>(
    catalog: &'a datazen_ui_api::Catalog,
    engine: &str,
    source: &str,
    bound: Option<&datazen_ui_api::NativeStructureTarget>,
    reference: &str,
) -> Option<(&'a str, &'a str, &'a str, bool)> {
    let relations = || {
        catalog.databases.iter().flat_map(|db| {
            db.schemas.iter().flat_map(move |schema| {
                schema
                    .tables
                    .iter()
                    .map(move |name| (db.name.as_str(), schema.name.as_str(), name.as_str()))
            })
        })
    };
    let mut sources = relations().filter(|(db, schema, table)| {
        *table == source
            && bound.is_none_or(|owner| owner.database == *db && owner.schema == *schema)
    });
    let (database, _, _) = sources.next()?;
    if sources.next().is_some() {
        return None;
    }
    let mut candidates = relations().filter(|(db, schema, table)| match engine {
        "postgresql" => *db == database && reference == format!("{schema}.{table}"),
        "mysql" => (*db == database && reference == *table) || reference == format!("{db}.{table}"),
        _ => *db == database && reference == *table,
    });
    let (db, schema, target) = candidates.next()?;
    let scoped = bound.is_some()
        || relations()
            .filter(|(_, _, name)| *name == target)
            .take(2)
            .count()
            > 1;
    (candidates.next().is_none() && (!scoped || engine != "sqlite"))
        .then_some((db, schema, target, scoped))
}

fn foreign_key_value(
    grid: &crate::data_grid::DataGrid,
    row: u32,
    column: u32,
) -> Option<serde_json::Value> {
    use crate::components::data_table::detail_panel::OwnedValue;
    match grid.detail_value(row, column) {
        OwnedValue::Text(value) => Some(serde_json::Value::String(value.to_owned())),
        OwnedValue::Scalar(value) => {
            let scalar: serde_json::Value = serde_json::from_str(value).ok()?;
            (scalar.is_number() || scalar.is_boolean()).then_some(scalar)
        }
        _ => None,
    }
}
