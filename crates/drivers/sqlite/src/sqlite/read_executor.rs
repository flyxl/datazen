//! Private per-statement read target. Pool reads still use the pool for every
//! statement; only a caller already holding a connection may select retained
//! mode. This module never starts transactions or performs extra probes.

use sqlx::SqliteConnection;
use sqlx::{
    query::{Query, QueryScalar},
    sqlite::{SqliteArguments, SqliteRow, SqliteStatement},
    Executor, FromRow, Sqlite, SqlitePool,
};

pub(super) enum ReadExecutor<'a> {
    Pool(&'a SqlitePool),
    Retained(&'a mut SqliteConnection),
}

impl ReadExecutor<'_> {
    pub(super) async fn prepare<'q>(
        &mut self,
        sql: &'q str,
    ) -> Result<SqliteStatement<'q>, sqlx::Error> {
        match self {
            Self::Pool(pool) => pool.prepare(sql).await,
            Self::Retained(connection) => connection.prepare(sql).await,
        }
    }

    pub(super) async fn fetch_all<'q>(
        &mut self,
        query: Query<'q, Sqlite, SqliteArguments<'q>>,
    ) -> Result<Vec<SqliteRow>, sqlx::Error> {
        match self {
            Self::Pool(pool) => query.fetch_all(*pool).await,
            Self::Retained(connection) => query.fetch_all(&mut **connection).await,
        }
    }

    pub(super) async fn fetch_optional_scalar<'q, O>(
        &mut self,
        query: QueryScalar<'q, Sqlite, O, SqliteArguments<'q>>,
    ) -> Result<Option<O>, sqlx::Error>
    where
        O: Send + Unpin,
        (O,): for<'r> FromRow<'r, SqliteRow>,
    {
        match self {
            Self::Pool(pool) => query.fetch_optional(*pool).await,
            Self::Retained(connection) => query.fetch_optional(&mut **connection).await,
        }
    }
}
