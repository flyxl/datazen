//! Parameterized, cancellable SQLite writes over a reviewed table.
use std::ops::Range;

use super::{expect_identity, inspect, open, CsvImportTarget, SqliteDriver};
use datazen_driver_api::{sql_identifiers::quote_ident_sql, ConnectionConfig, Value};
use sqlx::{sqlite::SqliteTransactionManager, SqlitePool, TransactionManager};

const BATCH_ROWS: usize = 500;
const BATCH_BYTES: usize = 512 * 1024;
const TRANSACTION_BATCHES: usize = 8;

#[derive(Clone, Copy)]
pub struct ImportExecution {
    pub transaction: bool,
    pub skip_errors: bool,
}

#[derive(Debug)]
pub struct ImportFailure {
    pub row: usize,
    pub message: String,
}

#[derive(Default)]
pub struct ImportOutcome {
    pub committed: usize,
    pub failed: Vec<ImportFailure>,
    pub stopped: Option<ImportFailure>,
    pub cancelled: bool,
}

struct Target<'a> {
    pool: &'a SqlitePool,
    path: &'a str,
    table: &'a str,
    reviewed: &'a CsvImportTarget,
    sql: String,
}

enum Failure {
    Constraint(ImportFailure),
    Fatal(ImportFailure),
    Cancelled,
}

fn is_constraint(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(error)
        if error.code().and_then(|code| code.parse::<i32>().ok())
            .is_some_and(|code| code & 0xff == 19))
}

fn constraint(row: usize) -> Failure {
    Failure::Constraint(ImportFailure {
        row,
        message: "A source row violates the target table constraints.".into(),
    })
}

impl SqliteDriver {
    pub async fn import_reviewed_rows(
        config: &ConnectionConfig,
        table: &str,
        reviewed: &CsvImportTarget,
        columns: &[String],
        rows: &[Vec<Value>],
        execution: ImportExecution,
        cancelled: impl Fn() -> bool,
        progress: impl Fn(usize, &ImportOutcome),
    ) -> Result<ImportOutcome, String> {
        if config.read_only {
            return Err("The import target is read-only.".into());
        }
        if columns.is_empty()
            || columns
                .iter()
                .enumerate()
                .any(|(n, name)| columns[..n].contains(name) || !reviewed.columns.contains(name))
            || rows.iter().any(|row| row.len() != columns.len())
        {
            return Err("The mapping is not valid for the reviewed SQLite table.".into());
        }
        if cancelled() {
            return Ok(ImportOutcome {
                cancelled: true,
                ..Default::default()
            });
        }
        let (pool, path, identity) = open(config, false).await?;
        let result = if identity != reviewed.identity {
            Err("The SQLite file changed. Preview the import again.".into())
        } else {
            let names = columns
                .iter()
                .map(|name| quote_ident_sql(name, '"'))
                .collect::<Vec<_>>()
                .join(", ");
            let params = vec!["?"; columns.len()].join(", ");
            let sql = format!(
                "INSERT OR ABORT INTO main.{} ({names}) VALUES ({params})",
                quote_ident_sql(table, '"')
            );
            let target = Target {
                pool: &pool,
                path: &path,
                table,
                reviewed,
                sql,
            };
            Ok(run(&target, rows, execution, &cancelled, &progress).await)
        };
        pool.close().await;
        result
    }
}

fn batches(rows: &[Vec<Value>]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut bytes = 0;
    for (index, row) in rows.iter().enumerate() {
        // Bound the amount of data one batch sends, including the separators
        // and escaping used by the React reference. Each value here is bound.
        let size = row
            .iter()
            .map(|value| match value {
                Value::String(text) => {
                    text.len() + text.bytes().filter(|b| *b == b'\'').count() + 4
                }
                _ => 32,
            })
            .sum::<usize>();
        if index > start && (index - start >= BATCH_ROWS || bytes + size > BATCH_BYTES) {
            ranges.push(start..index);
            start = index;
            bytes = 0;
        }
        bytes += size;
    }
    if start < rows.len() {
        ranges.push(start..rows.len());
    }
    ranges
}

async fn run(
    target: &Target<'_>,
    rows: &[Vec<Value>],
    execution: ImportExecution,
    cancelled: &impl Fn() -> bool,
    progress: &impl Fn(usize, &ImportOutcome),
) -> ImportOutcome {
    let mut result = ImportOutcome::default();
    let size = if execution.transaction {
        TRANSACTION_BATCHES
    } else {
        1
    };
    for chunk in batches(rows).chunks(size) {
        let range = chunk[0].start..chunk[chunk.len() - 1].end;
        match write(target, rows, range.clone(), cancelled).await {
            Ok(()) => result.committed += range.len(),
            Err(Failure::Constraint(_)) if execution.skip_errors => {
                for row in range.clone() {
                    match write(target, rows, row..row + 1, cancelled).await {
                        Ok(()) => result.committed += 1,
                        Err(Failure::Constraint(error)) => result.failed.push(error),
                        Err(Failure::Fatal(error)) => {
                            result.stopped = Some(error);
                            return result;
                        }
                        Err(Failure::Cancelled) => {
                            result.cancelled = true;
                            return result;
                        }
                    }
                    progress(row + 1, &result);
                }
            }
            Err(Failure::Constraint(error) | Failure::Fatal(error)) => {
                result.stopped = Some(error);
                break;
            }
            Err(Failure::Cancelled) => {
                result.cancelled = true;
                break;
            }
        }
        progress(range.end, &result);
    }
    result
}

async fn write(
    target: &Target<'_>,
    rows: &[Vec<Value>],
    range: Range<usize>,
    cancelled: &impl Fn() -> bool,
) -> Result<(), Failure> {
    if cancelled() {
        return Err(Failure::Cancelled);
    }
    let fatal = |message: &str| {
        Failure::Fatal(ImportFailure {
            row: range.start,
            message: message.into(),
        })
    };
    let mut tx = target
        .pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| {
            if cancelled() {
                Failure::Cancelled
            } else {
                fatal("Could not start the SQLite import transaction.")
            }
        })?;
    let outcome = async {
        expect_identity(target.path, &target.reviewed.identity).map_err(|e| fatal(&e))?;
        let inspected = inspect(&mut tx, target.table, target.reviewed.identity.clone())
            .await
            .map_err(|e| fatal(&e))?;
        if inspected != *target.reviewed {
            return Err(fatal("The SQLite table changed. Preview the import again."));
        }
        for index in range.clone() {
            if cancelled() {
                return Err(Failure::Cancelled);
            }
            let inserted = SqliteDriver::bind_values(sqlx::query(&target.sql), &rows[index])
                .execute(&mut *tx)
                .await
                .map_err(|error| {
                    if is_constraint(&error) {
                        constraint(index)
                    } else {
                        fatal("Could not write to the SQLite target table.")
                    }
                })?;
            if inserted.rows_affected() != 1 {
                return Err(fatal("SQLite did not report one inserted row."));
            }
        }
        if cancelled() {
            return Err(Failure::Cancelled);
        }
        Ok(())
    }
    .await;
    let failure = match outcome {
        // Keep ownership so a failed COMMIT (including a deferred foreign key)
        // can be explicitly rolled back before a skip-mode retry.
        Ok(()) => match SqliteTransactionManager::commit(&mut tx).await {
            Ok(()) => return Ok(()),
            Err(error) if is_constraint(&error) => constraint(range.start),
            Err(_) => fatal(
                "SQLite could not confirm the import outcome. Check the table before retrying.",
            ),
        },
        Err(error) => error,
    };
    tx.rollback().await.map_err(|_| {
        fatal("SQLite could not confirm rollback. Check the table before retrying.")
    })?;
    if cancelled() && matches!(failure, Failure::Constraint(_)) {
        return Err(Failure::Cancelled);
    }
    Err(failure)
}
