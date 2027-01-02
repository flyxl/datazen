use std::{
    collections::HashSet,
    sync::{Mutex, MutexGuard},
};

use datazen_driver_api::{
    result_origin::{direct_table_projection_relation, same_quoted_direct_projection},
    DriverError, QueryStreamEvent, SqlDialect, TableSchema, Value,
};

use super::{lock_export_stream, ExportError, TableDataSource};

pub(super) struct SqlUpdateProjection {
    columns: Vec<String>,
    table: String,
    identifiers: Vec<String>,
    keys: Vec<usize>,
    set: Vec<usize>,
}

impl SqlUpdateProjection {
    pub(super) fn from_schema(
        table: &str,
        schema: &TableSchema,
        requested: &[String],
        legacy_key_hint: Option<&str>,
        dialect: &dyn SqlDialect,
    ) -> Result<Self, ExportError> {
        let invalid = |message: &str| ExportError::Validation(message.to_owned());
        if schema.table_name != table {
            return Err(invalid("SQL UPDATE could not verify the selected table."));
        }
        if schema.table_options.supports_consistent_snapshot == Some(false) {
            return Err(invalid(
                "SQL UPDATE requires a verified stable table with a complete unique key.",
            ));
        }
        let physical = schema
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<HashSet<_>>();
        if physical.len() != schema.columns.len() || physical.is_empty() {
            return Err(invalid("SQL UPDATE requires an unambiguous table schema."));
        }
        if schema.primary_keys.is_empty() {
            return Err(invalid("SQL UPDATE requires a verified primary key."));
        }
        let named_keys = schema
            .primary_keys
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let flagged_keys = schema
            .columns
            .iter()
            .filter(|column| column.is_primary_key)
            .map(|column| column.name.as_str())
            .collect::<HashSet<_>>();
        if named_keys.len() != schema.primary_keys.len() {
            return Err(invalid("SQL UPDATE requires an unambiguous primary key."));
        }
        if named_keys != flagged_keys || !named_keys.is_subset(&physical) {
            return Err(invalid(
                "SQL UPDATE primary-key metadata disagrees with the table columns.",
            ));
        }
        if legacy_key_hint.is_some_and(|hint| !schema.primary_keys.iter().any(|key| key == hint)) {
            return Err(invalid(
                "SQL UPDATE key no longer matches the selected table.",
            ));
        }
        let columns: Vec<String> = if requested.is_empty() {
            schema
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect()
        } else {
            requested.to_vec()
        };
        let unique = columns.iter().map(String::as_str).collect::<HashSet<_>>();
        if unique.len() != columns.len() || !unique.is_subset(&physical) {
            return Err(invalid("SQL UPDATE requires unambiguous selected columns."));
        }
        let keys = schema
            .primary_keys
            .iter()
            .map(|key| {
                columns
                    .iter()
                    .position(|column| column == key)
                    .ok_or_else(|| {
                        invalid("Select every primary-key column for SQL UPDATE export.")
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let key_set = keys.iter().copied().collect::<HashSet<_>>();
        let set: Vec<_> = (0..columns.len())
            .filter(|index| !key_set.contains(index))
            .collect();
        if set.is_empty() {
            return Err(invalid(
                "SQL UPDATE needs at least one non-key column to SET.",
            ));
        }
        let identifiers = columns
            .iter()
            .map(|column| dialect.quote_ident(column))
            .collect();
        Ok(Self {
            columns,
            table: dialect.quote_ident(table),
            identifiers,
            keys,
            set,
        })
    }

    pub(super) fn columns(&self) -> &[String] {
        &self.columns
    }

    pub(super) fn exact_read_sql(
        &self,
        table_name: &str,
        relation_sql: &str,
        source: &TableDataSource,
    ) -> Result<String, ExportError> {
        let invalid = || {
            ExportError::Validation(
                "SQL UPDATE source is not a direct read of the verified qualified table.".into(),
            )
        };
        let named = format!("SELECT {} FROM {relation_sql}", self.identifiers.join(", "));
        let expected =
            direct_table_projection_relation(&named, &self.columns).ok_or_else(|| invalid())?;
        if expected.name != table_name || (expected.schema.is_none() && expected.catalog.is_none())
        {
            return Err(invalid());
        }
        match source {
            TableDataSource::Table => Ok(named),
            TableDataSource::Sql { sql } if same_quoted_direct_projection(&named, sql) => {
                Ok(sql.clone())
            }
            TableDataSource::Sql { .. } => Err(invalid()),
        }
    }

    pub(super) fn render_rows(
        &self,
        rows: &[Vec<Option<Value>>],
        columns: &[String],
        dialect: &dyn SqlDialect,
    ) -> Result<String, DriverError> {
        let unsupported = |message: &str| DriverError::QueryFailed(message.to_owned());
        if columns != self.columns.as_slice() {
            return Err(unsupported(
                "SQL UPDATE columns no longer match the verified schema.",
            ));
        }
        let mut output = String::new();
        for row in rows {
            if row.len() != self.columns.len() {
                return Err(unsupported("SQL UPDATE row is missing verified columns."));
            }
            for &index in &self.keys {
                if matches!(&row[index], None | Some(Value::Null)) {
                    return Err(unsupported(
                        "SQL UPDATE requires non-NULL primary-key values.",
                    ));
                }
            }
            if row.iter().any(Option::is_none) {
                return Err(unsupported(
                    "SQL UPDATE requires every selected cell to have a verified value.",
                ));
            }
            output.push_str("UPDATE ");
            output.push_str(&self.table);
            output.push_str(" SET ");
            self.append_assignments(&mut output, &self.set, ", ", row, dialect)?;
            output.push_str(" WHERE ");
            self.append_assignments(&mut output, &self.keys, " AND ", row, dialect)?;
            output.push_str(";\n");
        }
        Ok(output)
    }
    fn append_assignments(
        &self,
        output: &mut String,
        indexes: &[usize],
        separator: &str,
        row: &[Option<Value>],
        dialect: &dyn SqlDialect,
    ) -> Result<(), DriverError> {
        for (part, &index) in indexes.iter().enumerate() {
            let literal = dialect.try_format_sql_literal(&row[index]).map_err(|_| {
                DriverError::QueryFailed("SQL UPDATE could not safely render a row value.".into())
            })?;
            if part != 0 {
                output.push_str(separator);
            }
            output.push_str(&self.identifiers[index]);
            output.push_str(" = ");
            output.push_str(&literal);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct SqlUpdateStream {
    state: Mutex<StreamState>,
}

#[derive(Clone, Copy, Default)]
enum StreamState {
    #[default]
    AwaitingHeader,
    Rows,
    Ended,
    Done,
}

pub(super) struct SqlUpdateEvent<'a> {
    _state: MutexGuard<'a, StreamState>,
}

impl SqlUpdateStream {
    pub(super) fn admit_event(
        &self,
        event: &QueryStreamEvent,
        columns: &Mutex<Vec<String>>,
        format_error: &Mutex<Option<String>>,
    ) -> Option<SqlUpdateEvent<'_>> {
        let Ok(mut state) = self.state.lock() else {
            *lock_export_stream(format_error) =
                Some("SQL UPDATE stream could not be verified.".into());
            return None;
        };
        let mut error = lock_export_stream(format_error);
        if error.is_some() {
            return None;
        }
        let failure = match event {
            QueryStreamEvent::ExecutionStarted { .. }
                if matches!(*state, StreamState::AwaitingHeader) => None,
            QueryStreamEvent::StatementStart { index: 0, columns: actual, .. }
                if matches!(*state, StreamState::AwaitingHeader) => {
                    let expected = lock_export_stream(columns);
                    if actual.iter().map(|column| &column.name).eq(expected.iter()) {
                        *state = StreamState::Rows;
                        None
                    } else {
                        Some("SQL UPDATE statement columns no longer match the verified schema.")
                    }
                }
            QueryStreamEvent::Rows { index: 0, .. }
                if matches!(*state, StreamState::Rows) => None,
            QueryStreamEvent::StatementEnd { index: 0, truncated: false, .. }
                if matches!(*state, StreamState::Rows) => {
                    *state = StreamState::Ended;
                    None
                }
            QueryStreamEvent::Done { .. }
                if matches!(*state, StreamState::Ended | StreamState::Done) => {
                    *state = StreamState::Done;
                    None
                }
            QueryStreamEvent::Rows { .. } => Some("SQL UPDATE rows arrived without verified statement columns or after the statement ended."),
            QueryStreamEvent::StatementStart { .. } => Some("SQL UPDATE statement columns no longer match the verified schema."),
            _ => Some("SQL UPDATE statement was incomplete or did not match the verified source."),
        };
        if let Some(message) = failure {
            *error = Some(message.into());
            None
        } else {
            Some(SqlUpdateEvent { _state: state })
        }
    }

    pub(super) fn complete(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| matches!(*state, StreamState::Ended | StreamState::Done))
    }
}
