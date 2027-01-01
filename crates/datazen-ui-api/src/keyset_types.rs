//! Keyset (seek) paging vocabulary — ported from React
//! `packages/frontend/src/types/keyset.ts` (tasklist T234, 82 lines).
//!
//! The host's paging report in one small file, the front end's side of
//! the seek contract: how the page was read ([`PagingMode`]), why it
//! was not read by seek ([`KeysetUnavailableReason`]), the tagged
//! boundary values a seek compares against ([`CursorValue`]), the
//! column order of the page ([`OrderColumn`]), and the report itself
//! ([`PagePagingInfo`]). The front end believes the report — it does
//! not guess which strategy is in force. Pure contracts — no IO, no
//! state — so the module compiles for wasm32 exactly like its
//! `chart_types`/`filter_types` siblings, and the aggregate
//! `types/index.ts` re-exports every name the React file declares, so
//! the crate root carries the same names (the mounting rule
//! `chart_types` set). Every doc comment below is the React file's,
//! preserved.
//!
//! ## Dependency inventory
//!
//! None — the React file imports nothing. (The `json` leg's `unknown`
//! payload rides the crate's `unknown` rule — opaque
//! `serde_json::Value`, nulls included — which is a mapping, not an
//! import the React file makes.)
//!
//! ## Mirror rules applied
//!
//! - A React string-literal union becomes a Rust enum whose `as_str`
//!   pins the exact React literal and whose serde representation **is**
//!   that literal: `#[serde(rename_all = "camelCase")]` spells every
//!   variant as its TS spelling (`offset`/`keyset`;
//!   `driverUnsupported` … `notAdjacent`). The literal tables are
//!   pinned by tests, one row per variant.
//! - React's discriminated union (the `{ kind: … }` legs) becomes a
//!   serde-tagged enum: `#[serde(tag = "kind", rename_all =
//!   "camelCase")]` with struct legs keeps `{ kind: 'null' }` a unit
//!   variant and every other leg exactly `{ kind, value }` — the move
//!   `ai_types::chat`'s `AiChatAttribution` made. The tag is this
//!   file's whole point: the payload types follow the host's `Value`
//!   variants one-for-one (`Integer(i64)`, `Bytes(Vec<u8>)`,
//!   `Timestamp(String)`, `Json(serde_json::Value)` — driver-api's own
//!   payload types), so a boundary survives the "Rust → front end →
//!   Rust" trip with its variant *and* its literal intact. TS `number`
//!   payloads: the `integer` leg carries the JSON integer the host's
//!   `Value::Integer(i64)` emits, so it is `i64` — the host's full
//!   range, and a double would re-emit `3` as `3.0` and flip the
//!   literal; the `bytes` leg's `number[]` cells are the host's u8
//!   width.
//! - `interface` → struct; optional (`?:`) fields (`nextAfterKey`,
//!   `unavailableReason`) become `Option` with
//!   `#[serde(default, skip_serializing_if = "Option::is_none")]`, so
//!   an absent key round-trips as an absent key. No
//!   required-but-nullable field lives in this file, so no field keeps
//!   the explicit-`null` spelling.
//! - No `DEFAULT_*` constant lives in the React file, so there is no
//!   `Default` to port.
//! - React has no dedicated test for this file
//!   (`lib/__tests__/keysetPaging.test.ts` tests `lib/keysetPaging.ts`,
//!   another task), so the pins below are the port's own: every
//!   literal table, every Option's two states, the payload widths
//!   the legs claim — and, from the T234 audit round, the three
//!   unions' closures, the crate-root facade, the required-vs-
//!   optional split, and the float leg's f64 width, each pinned after
//!   its surviving mutant.

use serde::{Deserialize, Serialize};
use serde_json::Value;

wire_enum! {
    /// How a page was read.
    ///
    /// The mirror of the host's `PagingMode`: by offset (the page starts
    /// `page × pageSize` rows in) or by seek (the page starts after a value
    /// boundary that was read from a real row).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum PagingMode {
        Offset => "offset",
        Keyset => "keyset",
    }
}

wire_enum! {
    /// Why a page could not be read by seek.
    ///
    /// The mirror of the host's `KeysetUnavailableReason`. Every one of them
    /// is a **degradation**, not an error: the page is read by offset and
    /// the reason says why.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum KeysetUnavailableReason {
        DriverUnsupported => "driverUnsupported",
        NoStableOrder => "noStableOrder",
        NullableKeyColumn => "nullableKeyColumn",
        NullBoundary => "nullBoundary",
        PredicateUnavailable => "predicateUnavailable",
        NoPaginationClause => "noPaginationClause",
        StaleCursor => "staleCursor",
        NotAdjacent => "notAdjacent",
    }
}

/// One boundary value, **with its tag**.
///
/// The host's `Value` is untagged, so `[1, 2, 3]` reads as `Bytes` *or*
/// as `Json`. A boundary travels "Rust → front end → Rust", and
/// untagged it would change its variant on the way back — the seek
/// would then compare against the wrong literal, with no error
/// anywhere. The tag is what keeps the two apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CursorValue {
    /// `{ kind: 'null' }` — the boundary is SQL NULL; no value key rides
    /// the wire.
    Null,
    /// `{ kind: 'bool'; value: boolean }`.
    Bool { value: bool },
    /// `{ kind: 'integer'; value: number }` — the JSON integer the
    /// host's `Value::Integer(i64)` emits; `i64` keeps the host's range
    /// and the literal stable on the trip back.
    Integer { value: i64 },
    /// `{ kind: 'float'; value: number }`.
    Float { value: f64 },
    /// `{ kind: 'string'; value: string }`.
    String { value: String },
    /// `{ kind: 'bytes'; value: number[] }` — the host's
    /// `Value::Bytes(Vec<u8>)`; u8 is the cell width.
    Bytes { value: Vec<u8> },
    /// `{ kind: 'timestamp'; value: string }` — the host's
    /// `Value::Timestamp(String)` spelling, verbatim.
    Timestamp { value: String },
    /// `{ kind: 'json'; value: unknown }` — opaque JSON, nulls
    /// included.
    Json { value: Value },
}

/// React `OrderColumn` — one ordering column and its direction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderColumn {
    pub column: String,
    pub descending: bool,
}

/// React `PagePagingInfo` — what the host did about the paging of one
/// page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePagingInfo {
    /// The strategy that was used. **The front end believes this
    /// field**, not its own guess about which strategy is in force.
    pub mode: PagingMode,
    /// The real column order of the page, key columns included.
    pub order_columns: Vec<OrderColumn>,
    /// The key values of the last row, to be sent back for the next
    /// page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_after_key: Option<Vec<CursorValue>>,
    /// Set when the page was **not** read by seek: why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<KeysetUnavailableReason>,
    /// Rows were deleted while the user was paging.
    pub drift_suspected: bool,
}

#[cfg(test)]
mod tests;
