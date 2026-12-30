//! Stable identities used by catalog selection and saved setups.
use serde::{Deserialize, Serialize};

crate::state_macros::named_enum! {
    /// React `SchemaDiffObjectKind` = `'view' | DatabaseObjectKind` — the
    /// object categories a unified plan can address beyond tables (tables
    /// themselves travel as the plan's `tables` string list, not identities).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SchemaDiffObjectKindVm {
        View => "view",
        Function => "function",
        Procedure => "procedure",
        Trigger => "trigger",
        Sequence => "sequence",
        Type => "type",
    }
    pub fn wire_str;
    pub fn from_wire_str;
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

/// The kind walk order (`OBJECT_KINDS`).
pub const OBJECT_KINDS: [SchemaDiffObjectKindVm; 6] = [
    SchemaDiffObjectKindVm::View,
    SchemaDiffObjectKindVm::Type,
    SchemaDiffObjectKindVm::Sequence,
    SchemaDiffObjectKindVm::Function,
    SchemaDiffObjectKindVm::Procedure,
    SchemaDiffObjectKindVm::Trigger,
];

/// React `SchemaDiffObjectIdentity` (= backend-client's
/// `SchemaDiffDatabaseObject`), the six fields the key reads. The
/// optionals are React's `?: string | null`; absent and explicit `null`
/// are the same value after the key's `?? null` normalization.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
