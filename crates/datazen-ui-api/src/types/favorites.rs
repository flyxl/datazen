//! The favorites shape the aggregate declares — ported from React
//! `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` declares `FavoriteQuery` itself — a saved
//! statement. Since the file-first switch this is one `.sql` file under
//! the favorites root, named by `id`, with these fields in `--`
//! front-matter above the statement. backend-client's
//! `types/queryAssets.ts` declares a same-named `FavoriteQuery` for the
//! query-assets domain (the W8 web surface: "on the desktop this is one
//! `.sql` file … on the server it is a row. The wire shape is the same
//! either way") — that port lands with its own module; this is the
//! aggregate's frontend declaration, exactly the split React has, and the
//! field lists are identical (the query-assets twin is the audit path).
//!
//! Pure contract — the front-matter parse and the IPC both cross this
//! shape — so the wire family's camelCase serde law applies, and the
//! module compiles for wasm32 exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

/// React `FavoriteQuery` — one saved statement.
///
/// `updatedAt`, `database`, `keyword` and `folder` are `?: string | null`
/// — null on the wire when set to `None`, absent also accepted — because
/// the file front-matter and the server row both emit explicit nulls for
/// known-absent values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteQuery {
    pub id: String,
    pub connection_id: String,
    pub title: String,
    pub sql: String,
    pub created_at: String,
    /// Absent when the file carries no `updatedAt`, or the change predates
    /// it. Null on the wire when set to `None`; absent also accepted.
    pub updated_at: Option<String>,
    /// Target database the statement was saved against, for later
    /// re-binding. Null on the wire when set to `None`; absent also
    /// accepted.
    pub database: Option<String>,
    /// Reserved for the keyword track; parsed and round-tripped, not yet
    /// bound. Null on the wire when set to `None`; absent also accepted.
    pub keyword: Option<String>,
    /// Directory relative to the favorites root, `/`-separated. Absent =
    /// root. Null on the wire when set to `None`; absent also accepted.
    pub folder: Option<String>,
}

#[cfg(test)]
mod tests;
