//! The driver-sdk re-export members the aggregate still owed — ported from
//! React `packages/frontend/src/types/index.ts` (tasklist T211).
//!
//! React's `types/index.ts` re-exports nine tunnel names and seven catalog
//! names from `@datazen/driver-sdk`. Most of them already have Rust homes:
//! `TunnelKind`, `SshAuthMethod`, `HttpProxyTunnelConfig`,
//! `WebSocketTunnelConfig`, `SavedTunnel` and `SshTunnelConfig`'s family live
//! in this crate's `connection_types` (T128 — the `types/connection.ts`
//! facade port, whose own re-export groups are the same driver-sdk names);
//! `TableType`, `TableInfo`, `ColumnSchema`, `IndexInfo`, `ForeignKeyInfo`
//! and `TableSchema` live there too. The aggregate re-exports those from
//! `connection_types` and never redefines them.
//!
//! What was still missing — and what this module owns:
//!
//! | React name | Rust side found | decision here |
//! |---|---|---|
//! | `TunnelSource` | none (driver-sdk declares it; no Rust mirror anywhere) | port: closed enum |
//! | `SavedTunnelSummary` | none (secret-free projection, G9) | port |
//! | `TunnelUsage` | none | port |
//! | `TableOptionsSnapshot` | none in this crate — the driver-api twin exists (`schema_metadata.rs`, with `skip_serializing_if` on all three legs) | wasm-safe local mirror, same wire shape |
//! | `SavedTunnelSshConfig` | `connection_types::SshTunnelConfig` — T128's documented fold (field-identical; the TS split existed for a package boundary this crate does not have) | alias re-export from the aggregate, no second definition |
//!
//! `SavedTunnelSummary.kind` reuses `connection_types::SavedTunnelKind` — the
//! `Exclude<TunnelKind, 'none'>` narrowing T128 already named — so the two
//! tunnel vocabularies stay one vocabulary.
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

use crate::connection_types::SavedTunnelKind;

wire_enum! {
    /// React `TunnelSource = 'none' | 'saved' | 'inline'` — which control owns
    /// the tunnel reference in the connection form.
    ///
    /// Single source of truth replacing the previous "kind select + saved
    /// select" pair that overwrote each other (the driver-sdk comment's own
    /// story): `none` → direct connection, `saved` → references a
    /// `SavedTunnel` by `tunnelId`, `inline` → one-off tunnel configured in the
    /// form itself.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum TunnelSource {
        None => "none",
        Saved => "saved",
        Inline => "inline",
    }
}

/// React `SavedTunnelSummary` — the secret-free projection of `SavedTunnel`
/// returned by `get_tunnel_summaries`.
///
/// Lists and pickers only ever need name + kind, so decrypted credentials
/// never reach the webview for rendering (the driver-sdk G9 ruling the TS
/// comment records). `kind` reuses [`SavedTunnelKind`] — the
/// `Exclude<TunnelKind, 'none'>` narrowing — because a stored tunnel is
/// always one of the three real strategies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTunnelSummary {
    pub id: String,
    pub name: String,
    pub kind: SavedTunnelKind,
}

/// React `TunnelUsage` — the connections referencing a saved tunnel
/// (`get_tunnel_usage`). Two parallel lists: ids and display names, in the
/// same order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelUsage {
    pub connection_ids: Vec<String>,
    pub connection_names: Vec<String>,
}

/// React `TableOptionsSnapshot` — the per-table storage options the schema
/// panels diff.
///
/// Wasm-safe local mirror of driver-api's `schema_metadata::TableOptionsSnapshot`
/// with the same wire shape. All three fields are
/// `?: string | null` in TS, and the twin declares them
/// `skip_serializing_if` — so absent stays absent on the wire (the twin's
/// own emission), while `null` and absent both decode (serde `Option`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableOptionsSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charset: Option<String>,
}

#[cfg(test)]
mod tests;
