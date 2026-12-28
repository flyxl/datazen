//! Port of
//! `packages/frontend/src/windows/schema-diff/schemaDiffObjectIdentity.ts`
//! (T363): the stable identity key of a unified schema-migration object.
//!
//! The React file is a single function, `schemaDiffObjectIdentityKey`: it
//! folds an object identity into `JSON.stringify([kind, schema ?? null,
//! name, signature ?? null, targetSchema ?? null, targetName ?? null])`.
//! The key is what keeps two same-named objects apart — a PostgreSQL
//! routine overload (same schema/name, different `signature`) and a
//! trigger attached to a different relation (same schema/name, different
//! `targetName`) must never collapse into one selection entry.
//!
//! ## What maps where
//!
//! - `SchemaDiffObjectIdentity` — the type alias whose single source is
//!   `@datazen/backend-client`'s `SchemaDiffDatabaseObject` (driver-api's
//!   `DatabaseObject` is the exact wire twin) — becomes
//!   [`SchemaDiffObjectIdentityVm`]. `datazen-ui` does not depend on the
//!   client crate and `datazen-ui-api`'s `DatabaseObject` is the
//!   frontend-narrowed twin (no `signature`/`targetSchema`/`targetName`,
//!   no `view` kind), so the wire shape lands here as a `*Vm` projection
//!   — the deploy panel's pattern; the Rust host converts into it (the
//!   T379 `commands/schemaDiff` seam).
//! - `SchemaDiffObjectKind` (`'view' | DatabaseObjectKind`) becomes
//!   [`SchemaDiffObjectKindVm`], the closed six-literal union carrying
//!   its wire spelling.
//! - `schemaDiffObjectIdentityKey` becomes
//!   [`schema_diff_object_identity_key`]: serde_json's compact array
//!   encoding — the `metadata_session_key` convention — is
//!   byte-for-byte `JSON.stringify` for these primitives (`"`/`\`
//!   escaped, `\b\t\n\f\r` short escapes, other control chars as
//!   lowercase `\u00xx`, non-ASCII raw UTF-8), and `?? null` is
//!   `Option::None` → `null`. In TypeScript an absent optional and an
//!   explicit `null` optional are different inputs that the `?? null`
//!   folds together; Rust's `Option::None` is that one folded value.
//!
//! ## Keys
//!
//! The React file has no `data-testid` values. The derived key itself is
//! the contract: the compact JSON array string, in the field order kind,
//! schema, name, signature, targetSchema, targetName. Its consumers —
//! `useSchemaDiffUnifiedObjects` (selection filter/restore/toggle/
//! select-all), `SchemaDiffUnifiedObjectsPicker` (row keys) and
//! `useSchemaDiffSavedSetups` (parsed-config duplicate rejection) — are
//! later tasks of this window's track and must keep calling this one
//! function, never a re-derived format.

// The serde derives ride the clipboard-config wire (T377's
// SchemaDiffConfigJson carries identity lists).
use serde::{Deserialize, Serialize};

/// React `SchemaDiffObjectKind` = `'view' | DatabaseObjectKind` — the
/// object categories a unified plan can address beyond tables (tables
/// themselves travel as the plan's `tables` string list, not identities).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // reusable port; wired by the schema-diff wizard track
pub enum SchemaDiffObjectKindVm {
    View,
    Function,
    Procedure,
    Trigger,
    Sequence,
    Type,
}

impl serde::Serialize for SchemaDiffObjectKindVm {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.wire_str())
    }
}

impl<'de> serde::Deserialize<'de> for SchemaDiffObjectKindVm {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::from_wire_str(&value).ok_or_else(|| {
            serde::de::Error::custom(format!("unknown schema-diff object kind: {value}"))
        })
    }
}

#[allow(dead_code)] // reusable port; wired by the schema-diff wizard track
impl SchemaDiffObjectKindVm {
    /// The wire spelling (the `as_str` twin of the ui-api kind enums).
    pub fn wire_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Function => "function",
            Self::Procedure => "procedure",
            Self::Trigger => "trigger",
            Self::Sequence => "sequence",
            Self::Type => "type",
        }
    }

    /// The wire spelling's parse twin (serde + host conversion use it).
    pub fn from_wire_str(value: &str) -> Option<Self> {
        match value {
            "view" => Some(Self::View),
            "function" => Some(Self::Function),
            "procedure" => Some(Self::Procedure),
            "trigger" => Some(Self::Trigger),
            "sequence" => Some(Self::Sequence),
            "type" => Some(Self::Type),
            _ => None,
        }
    }
}

/// React `SchemaDiffObjectIdentity` (= backend-client's
/// `SchemaDiffDatabaseObject`), the six fields the key reads. The
/// optionals are React's `?: string | null`; absent and explicit `null`
/// are the same value after the key's `?? null` normalization.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)] // reusable port; wired by the schema-diff wizard track
pub struct SchemaDiffObjectIdentityVm {
    pub kind: SchemaDiffObjectKindVm,
    /// Null when the engine has no schema level.
    pub schema: Option<String>,
    pub name: String,
    /// PostgreSQL routine identity arguments — disambiguates overloaded
    /// functions/procedures without putting SQL syntax into `name`.
    pub signature: Option<String>,
    /// Schema of the relation a trigger is attached to, when the driver
    /// exposes it.
    pub target_schema: Option<String>,
    /// Name of the relation a trigger is attached to, when the driver
    /// exposes it.
    pub target_name: Option<String>,
}

/// React `schemaDiffObjectIdentityKey` (`schemaDiffObjectIdentity.ts:4`):
/// `JSON.stringify([kind, schema ?? null, name, signature ?? null,
/// targetSchema ?? null, targetName ?? null])`.
///
/// serde_json's compact array output matches `JSON.stringify` byte for
/// byte on these primitives; `unwrap_or_default` is the inert branch — a
/// `json!` array of strings and nulls always serializes.
#[allow(dead_code)] // reusable port; wired by the schema-diff wizard track
pub fn schema_diff_object_identity_key(object: &SchemaDiffObjectIdentityVm) -> String {
    serde_json::to_string(&serde_json::json!([
        object.kind.wire_str(),
        object.schema.as_deref(),
        object.name.as_str(),
        object.signature.as_deref(),
        object.target_schema.as_deref(),
        object.target_name.as_deref(),
    ]))
    .unwrap_or_default()
}
