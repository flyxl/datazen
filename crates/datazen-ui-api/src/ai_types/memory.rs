//! The AI memory vocabulary — React `types/ai.ts` lines 67–76 (settings)
//! and 285–444 (references, entries, pages, stats, and the create/update/
//! list inputs).
//!
//! The memory backend owns these rows; the UI consumes them through the
//! `commands/ai.ts` memory surface (its port task). Every enum here is a
//! closed string union; `AiMemoryEntry`'s scope/kind/status/sensitivity/
//! source fields are the enum columns, while `AiMemoryReference.kind` /
//! `.scope` stay plain strings — React declares them `string` there, so
//! the citation metadata does not narrow them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

wire_enum! {
    /// React `AiMemoryCloudPolicy = 'normal_only' | 'allow_internal' |
    /// 'disable_cloud'` — which memories may leave the machine.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemoryCloudPolicy {
        NormalOnly => "normal_only",
        AllowInternal => "allow_internal",
        DisableCloud => "disable_cloud",
    }
}

impl Default for AiMemoryCloudPolicy {
    /// React's `defaultAiMemorySettings.cloudPolicy` is `normal_only`.
    fn default() -> Self {
        Self::NormalOnly
    }
}

/// React `AiMemorySettings` — the opt-in switch panel. All four fields are
/// required (a settings host always materializes the whole object).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemorySettings {
    /// Opt-in switch. Older configs omit this and therefore stay disabled.
    pub enabled: bool,
    pub auto_learn: bool,
    pub cloud_policy: AiMemoryCloudPolicy,
    /// True after the first-use privacy explanation was acknowledged.
    pub privacy_acknowledged: bool,
}

/// React `defaultAiMemorySettings` — the exact literal object.
pub const DEFAULT_AI_MEMORY_SETTINGS: AiMemorySettings = AiMemorySettings {
    enabled: false,
    auto_learn: false,
    cloud_policy: AiMemoryCloudPolicy::NormalOnly,
    privacy_acknowledged: false,
};

/// React `AiMemoryReference` — non-secret citation metadata for one memory
/// injected into a chat run. `kind`/`scope` are plain strings on the React
/// interface (the backend's vocabulary, not narrowed by the UI contract).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryReference {
    /// Stable answer reference (`M1`, `M2`, …).
    pub reference: String,
    pub id: String,
    pub subject: String,
    pub kind: String,
    pub scope: String,
    pub score: f64,
}

impl AiMemoryReference {
    pub fn new(
        reference: impl Into<String>,
        id: impl Into<String>,
        subject: impl Into<String>,
        kind: impl Into<String>,
        scope: impl Into<String>,
    ) -> Self {
        Self {
            reference: reference.into(),
            id: id.into(),
            subject: subject.into(),
            kind: kind.into(),
            scope: scope.into(),
            score: 0.0,
        }
    }

    pub fn score(mut self, score: f64) -> Self {
        self.score = score;
        self
    }
}

wire_enum! {
    /// React `AiMemoryScopeKind` — the scope column an entry is keyed to.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemoryScopeKind {
        Org => "org",
        Organization => "organization",
        User => "user",
        Connection => "connection",
        Database => "database",
        Schema => "schema",
        Table => "table",
        Column => "column",
    }
}

wire_enum! {
    /// React `AiMemoryKind` — what the entry remembers.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemoryKind {
        Preference => "preference",
        Glossary => "glossary",
        Relationship => "relationship",
        Pattern => "pattern",
        Correction => "correction",
        Environment => "environment",
        Negative => "negative",
        SchemaNote => "schema_note",
    }
}

wire_enum! {
    /// React `AiMemoryStatus` — the entry lifecycle.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemoryStatus {
        Candidate => "candidate",
        Active => "active",
        Rejected => "rejected",
        Archived => "archived",
        Stale => "stale",
    }
}

wire_enum! {
    /// React `AiMemorySensitivity` — who may see the entry.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemorySensitivity {
        Normal => "normal",
        Internal => "internal",
        Secret => "secret",
    }
}

wire_enum! {
    /// React `AiMemorySource` — how the entry came to be.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum AiMemorySource {
        Explicit => "explicit",
        Correction => "correction",
        Usage => "usage",
        Feedback => "feedback",
        SchemaNote => "schema_note",
        Import => "import",
        Org => "org",
    }
}

/// React `AiMemoryEntry` — one memory row, as the memory panel and the
/// backend exchange it.
///
/// The scope address fields (`connectionId` … `columnName`) and the
/// timestamp fields are **required-but-nullable** (`string | null` without
/// `?`): they serialize as an explicit `null` when `None` — no
/// `skip_serializing_if`, so the keys stay present on the wire. On the
/// read side `None` covers both spellings (serde's implicit Option default
/// also accepts a missing key; the declared contract says the key is
/// always there, so the tolerance only widens what loads). `conflict` is
/// the one optional field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryEntry {
    pub id: String,
    pub scope_type: AiMemoryScopeKind,
    pub scope_id: String,
    pub connection_id: Option<String>,
    pub database_name: Option<String>,
    pub schema_name: Option<String>,
    pub table_name: Option<String>,
    pub column_name: Option<String>,
    pub kind: AiMemoryKind,
    pub subject: String,
    pub content: String,
    /// `Record<string, unknown> | null` — opaque structured payload.
    pub structured_json: Option<Value>,
    pub source: AiMemorySource,
    pub source_ref: Option<String>,
    pub confidence: f64,
    pub sensitivity: AiMemorySensitivity,
    pub status: AiMemoryStatus,
    pub pinned: bool,
    /// True when a learned candidate collides with an active slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<bool>,
    pub use_count: u64,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// React `AiMemoryPage` — one listing page of [`AiMemoryEntry`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryPage {
    pub entries: Vec<AiMemoryEntry>,
    pub total: u64,
    pub limit: u64,
    pub offset: u64,
}

/// React `AiMemoryStats` — aggregate counts for the memory panel.
/// The `Record<string, number>` maps become `BTreeMap`: JS object key
/// order is insertion order, but these are count lookups keyed by status/
/// kind/scope name, so sorted iteration is inert on the wire semantic.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryStats {
    pub total: u64,
    pub by_status: BTreeMap<String, u64>,
    pub by_kind: BTreeMap<String, u64>,
    pub by_scope: BTreeMap<String, u64>,
}

/// React `AiMemoryCreateInput` — the create form's payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryCreateInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub scope_type: AiMemoryScopeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_name: Option<String>,
    pub kind: AiMemoryKind,
    pub subject: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<AiMemorySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<AiMemorySensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AiMemoryStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

/// React `AiMemoryCorrectionInput` — one SQL correction to learn from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryCorrectionInput {
    pub original_sql: String,
    pub new_sql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

/// React `AiMemorySqlSample` — one sampled statement for extraction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemorySqlSample {
    pub sql: String,
    pub observed_at: String,
}

/// React `AiMemoryExtractionInput` — the batch extraction request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryExtractionInput {
    pub sql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<AiMemorySqlSample>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_days: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_occurrences: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_output_json: Option<String>,
}

/// React `AiMemoryStaleInput` — which scope subtree to mark stale.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryStaleInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
}

/// React `AiMemoryUpdateInput` — a partial update; every field optional.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryUpdateInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AiMemoryKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_json: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<AiMemorySensitivity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AiMemoryStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

/// React `AiMemoryListParams` — the listing filter; every field optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMemoryListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_type: Option<AiMemoryScopeKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AiMemoryStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<AiMemoryKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
}

#[cfg(test)]
mod tests;
