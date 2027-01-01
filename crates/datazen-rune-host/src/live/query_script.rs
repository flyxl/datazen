//! Native SQL script validation and ordered result collection.

use datazen::execution::domain::sql_guard::{check_sql, sql_main_keyword, tokenize_sql};
use datazen_driver_api::query_editor::{QueryEditor, ScriptValidation};
use datazen_driver_api::resource::{ResultChunk, StatementSummary};
use datazen_driver_api::Value as Cell;
use datazen_ui_api::{NativeQueryPage, TablePage};
use serde_json::Value;

impl super::LiveSession {
    pub(super) fn query_editor(&self) -> Option<&'static QueryEditor> {
        self.handle.as_ref()?;
        self.driver.as_ref()?.query_editor()
    }

    pub(super) fn catalog_database(&self) -> Option<&str> {
        let editor = self.query_editor()?;
        self.database.as_deref().or(editor.implicit_database)
    }
}

pub(super) fn single_read(editor: Option<&QueryEditor>, sql: &str) -> bool {
    editor.is_some_and(|e| (e.split)(sql).is_ok_and(|parts| parts.len() == 1))
        && sql_main_keyword(sql).as_deref() == Some("SELECT")
        && check_sql(sql, true, false).is_ok()
}

pub(super) fn statements(editor: &QueryEditor, sql: &str) -> Result<Vec<String>, String> {
    let statements = (editor.split)(sql)?;
    if !(2..=20).contains(&statements.len()) {
        return Err(editor.count_error.into());
    }
    for statement in &statements {
        let starts_select = tokenize_sql(statement)
            .first()
            .is_some_and(|token| token.eq_ignore_ascii_case("select"));
        if !starts_select
            || (matches!(editor.validation, ScriptValidation::ReadOnlySelect)
                && check_sql(statement, true, false).is_err())
        {
            return Err(editor.statement_error.into());
        }
    }
    Ok(statements)
}

#[cfg(test)]
mod validation_tests;

// The existing native renderer draws one fixed-width integer bar per row.
const MAX_AUTO_CHART_ROWS: usize = 12;

fn exact_bar_value(cell: Option<&Cell>) -> bool {
    match cell {
        Some(Cell::Integer(value)) => u32::try_from(*value).is_ok(),
        Some(Cell::Float(value)) => {
            (0.0..=f64::from(u32::MAX)).contains(value) && value.fract() == 0.0
        }
        _ => false,
    }
}

/// Metadata for a statement is admissible only if every observation agrees.
/// A contradictory late observation must not repurpose already collected rows.
#[derive(Default)]
enum ColumnTypes {
    #[default]
    Missing,
    Aligned(Vec<(String, String)>),
    Rejected,
}

impl ColumnTypes {
    fn observe(&mut self, header: &[Value], indexed: bool) {
        if matches!(self, Self::Rejected) {
            return;
        }
        let columns: Option<Vec<_>> = indexed
            .then(|| {
                header
                    .iter()
                    .map(|column| {
                        let name = column.get("name")?.as_str()?;
                        let data_type = match column.get("dataType") {
                            None | Some(Value::Null) => "",
                            Some(Value::String(value)) => value.as_str(),
                            _ => return None,
                        };
                        Some((name.to_owned(), data_type.to_owned()))
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .flatten();
        match (columns, &*self) {
            (Some(columns), Self::Missing) => *self = Self::Aligned(columns),
            (Some(columns), Self::Aligned(previous)) if previous == &columns => {}
            _ => *self = Self::Rejected,
        }
    }

    fn for_page(self, names: &[String], rows: &[Vec<String>]) -> Vec<String> {
        let Self::Aligned(columns) = self else {
            return Vec::new();
        };
        if columns.len() != names.len()
            || !columns
                .iter()
                .zip(names)
                .all(|((name, _), shown)| name == shown)
            || !rows.iter().all(|row| row.len() == names.len())
        {
            return Vec::new();
        }
        columns
            .into_iter()
            .map(|(_, data_type)| data_type)
            .collect()
    }
}

#[derive(Default)]
struct Page {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    null_cells: Vec<Vec<bool>>,
    has_metadata: bool,
    column_types: ColumnTypes,
    has_rows: bool,
    observed_sql: Option<String>,
    conflicting_sql: bool,
    summary: Option<StatementSummary>,
    truncated: bool,
    chart_columns: Option<Vec<bool>>,
}

impl Page {
    fn push_row(&mut self, row: Vec<Option<Cell>>, detect_chart: bool) {
        if detect_chart && self.rows.len() < MAX_AUTO_CHART_ROWS {
            if let Some(columns) = self.chart_columns.as_mut() {
                for (index, supported) in columns.iter_mut().enumerate() {
                    *supported &= exact_bar_value(row.get(index).and_then(Option::as_ref));
                }
            } else {
                self.chart_columns = Some(
                    row.iter()
                        .map(|cell| exact_bar_value(cell.as_ref()))
                        .collect(),
                );
            }
        }
        self.null_cells.push(
            row.iter()
                .map(|cell| matches!(cell, None | Some(Cell::Null)))
                .collect(),
        );
        self.rows
            .push(row.into_iter().map(super::cell_to_text).collect());
    }

    fn has_chartable_values(&self) -> bool {
        if !self.has_metadata
            || self.truncated
            || !(1..=MAX_AUTO_CHART_ROWS).contains(&self.rows.len())
            || !self.rows.iter().all(|row| row.len() == self.columns.len())
        {
            return false;
        }
        // Choose the same first parseable column as the Native bar renderer.
        // The display strings identify that column, but only the actual typed
        // wire values can decide eligibility: numeric-looking text is not a bar.
        let value_col = (0..self.columns.len()).find(|&col| {
            self.rows
                .iter()
                .any(|row| row[col].trim().parse::<f64>().is_ok())
        });
        value_col
            .and_then(|col| self.chart_columns.as_ref()?.get(col))
            .copied()
            == Some(true)
    }
}

pub(super) struct CollectedPage {
    pub(super) page: NativeQueryPage,
    pub(super) affected_rows: Option<u64>,
    pub(super) truncated_to: Option<u32>,
    pub(super) chartable_values: bool,
    pub(super) observed_sql: Option<String>,
}

pub(super) struct ResultPages {
    pages: Vec<Page>,
    script: bool,
    display_limit: Option<u32>,
    detect_chart: bool,
}

impl ResultPages {
    pub(super) fn new(
        count: usize,
        script: bool,
        display_limit: Option<u32>,
        detect_chart: bool,
    ) -> Self {
        Self {
            pages: (0..count).map(|_| Page::default()).collect(),
            script,
            display_limit,
            detect_chart,
        }
    }

    pub(super) fn push(&mut self, output: Value) -> Result<(), String> {
        if output["kind"] == "statementSummary" {
            if let Ok(summary) = serde_json::from_value::<StatementSummary>(output) {
                if let Some(page) = self.pages.get_mut(summary.statement_index) {
                    // The statement's final total is not a row-batch increment.
                    page.summary = Some(summary);
                }
            }
            return Ok(());
        }
        if output["kind"] == "statementMetadata" {
            let index = output["statementIndex"]
                .as_u64()
                .and_then(|index| usize::try_from(index).ok());
            if self.script && index.is_none() {
                return Err("Statement metadata has no valid index.".into());
            }
            let Some(page) = self.pages.get_mut(index.unwrap_or(0)) else {
                return if self.script {
                    Err("Unexpected statement metadata index.".into())
                } else {
                    Ok(())
                };
            };
            if let Some(columns) = output["columns"].as_array() {
                let names: Vec<String> = columns
                    .iter()
                    .filter_map(|column| column["name"].as_str())
                    .map(str::to_owned)
                    .collect();
                if self.script && names.len() != columns.len() {
                    return Err("Statement metadata has an invalid column name.".into());
                }
                // PostgreSQL publishes metadata through the resource stream
                // and the host emits the completed statement metadata again.
                // An identical header is idempotent, but disagreement would
                // make it unsafe to render the rows as belonging to this tab.
                if self.script && page.has_metadata && page.columns != names {
                    return Err("Conflicting statement metadata.".into());
                }
                page.column_types.observe(columns, index.is_some());
                page.columns = names;
                page.has_metadata = true;
            } else if self.script {
                return Err("Statement metadata has no column list.".into());
            } else {
                page.column_types = ColumnTypes::Rejected;
            }
            return Ok(());
        }
        let Ok(chunk) = serde_json::from_value::<ResultChunk>(output) else {
            return Ok(());
        };
        let Some(page) = self.pages.get_mut(chunk.statement_index) else {
            return if self.script {
                Err("Unexpected statement result index.".into())
            } else {
                Ok(())
            };
        };
        if self.script {
            match &page.observed_sql {
                Some(sql) if sql != chunk.sql.trim() => page.conflicting_sql = true,
                None => page.observed_sql = Some(chunk.sql.trim().to_owned()),
                Some(_) => {}
            }
        }
        // Some result providers return a whole artifact chunk. Keep only
        // the requested prefix regardless of chunk boundaries, but consume
        // terminal metadata and all completion artifacts normally.
        let available = self.display_limit.map_or(usize::MAX, |limit| {
            (limit as usize).saturating_sub(page.rows.len())
        });
        page.truncated |= chunk.rows.len() > available;
        for row in chunk.rows.into_iter().take(available) {
            page.push_row(row, self.detect_chart);
        }
        page.has_rows = true;
        Ok(())
    }

    pub(super) fn finish(self) -> Result<Vec<CollectedPage>, String> {
        if self.script
            && self.pages.iter().any(|page| {
                // PostgreSQL has a typed terminal summary even for an empty
                // SELECT. Never invent a page without metadata and completion.
                !page.has_metadata
                    || page.columns.is_empty()
                    || !(page.has_rows || page.summary.is_some())
            })
        {
            return Err("The SELECT script returned incomplete statement results.".into());
        }
        let display_limit = self.display_limit;
        Ok(self
            .pages
            .into_iter()
            .map(|page| {
                let total = page.rows.len() as u32;
                let chartable_values = page.has_chartable_values();
                let column_types = page.column_types.for_page(&page.columns, &page.rows);
                let affected_rows = if page.has_metadata && page.columns.is_empty() && total == 0 {
                    page.summary.and_then(|summary| {
                        let verb = sql_main_keyword(&summary.sql)?;
                        matches!(verb.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE")
                            .then_some(summary.rows_affected)
                            .flatten()
                    })
                } else {
                    None
                };
                CollectedPage {
                    page: NativeQueryPage {
                        page: TablePage {
                            table: "result".into(),
                            columns: page.columns,
                            rows: page.rows,
                            page: 0,
                            page_size: total.max(1),
                            total_rows: total,
                            sort: None,
                            filter: None,
                            primary_key: Vec::new(),
                            read_only: Some("query result".into()),
                        },
                        column_types,
                        null_cells: page.null_cells,
                    },
                    affected_rows,
                    chartable_values,
                    observed_sql: page.observed_sql.filter(|_| !page.conflicting_sql),
                    truncated_to: display_limit.filter(|_| page.truncated),
                }
            })
            .collect())
    }
}

#[cfg(test)]
mod auto_chart_tests;

#[cfg(test)]
mod query_type_tests;
