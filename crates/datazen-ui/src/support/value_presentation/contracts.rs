//! Port of `packages/extension-points/src/valuePresentation/contracts.ts`
//! (the valuePresentation slice of the extension-points package — not a
//! ledger task of its own; it lands here beside its first in-tree
//! consumer, per the area module's boundary note).
//!
//! The React package exists to sandbox third-party extensions; the Rust
//! host has no extension sandbox, so the contract surface shrinks to
//! exactly what the presentation pipeline consumes: the value/context/
//! environment shapes, the two result kinds, the config-validation
//! contract and the contribution trait itself.
//!
//! # What maps where
//!
//! - `PresentationValue` (null | undefined | string | number | boolean |
//!   bigint | readonly unknown[] | Readonly<Record<...>>) becomes
//!   `&serde_json::Value` — JSON is the transport the values arrive on.
//!   `undefined` collapses into `Null` (both answer the `null` fallback),
//!   and bigint has no JSON form: exact integers beyond 2^53 arrive as
//!   i64/u64 `Number`s and the contribution routes them through the
//!   *string* parse path (React's BigInt rule: decimal text, no f64
//!   approximation).
//! - `PreparedPresentation` / `ValuePresentationContribution` (interfaces
//!   with methods) become object-safe traits; `prepare` returns a boxed
//!   presenter, exactly the React "process-internal, never persisted"
//!   contract.
//! - `ColumnPresentationOverride` carries serde derives with React's
//!   stored spellings (`{"mode":"custom","rendererId":…,"options":…}`) —
//!   the settings store persists these verbatim (T037/T182).

use serde::{Deserialize, Serialize};

/// The presentation semantics of a column
/// (React `PresentationColumnContext['semanticKind']`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticKind {
    Instant,
    LocalDatetime,
    Date,
    Time,
    Number,
    Text,
    Other,
}

/// A value's source location (host-owned identity, no credentials).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSource<'a> {
    pub connection_id: &'a str,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: &'a str,
    pub column: &'a str,
}

/// Table identity without a column name, borrowed from existing metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSourceBase<'a> {
    pub connection_id: &'a str,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: &'a str,
}

impl<'b> ColumnSourceBase<'b> {
    pub fn with_column<'a>(&self, column: &'a str) -> ColumnSource<'a>
    where
        'b: 'a,
    {
        ColumnSource {
            connection_id: self.connection_id,
            database: self.database,
            namespace: self.namespace,
            table: self.table,
            column,
        }
    }
}

impl<'a> ColumnSource<'a> {
    pub fn base(self) -> ColumnSourceBase<'a> {
        ColumnSourceBase {
            connection_id: self.connection_id,
            database: self.database,
            namespace: self.namespace,
            table: self.table,
        }
    }
}

/// Owned table identity for retained dialog state and presentation plan keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedColumnSource {
    pub connection_id: String,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub table: String,
}

impl OwnedColumnSource {
    pub fn base(&self) -> ColumnSourceBase<'_> {
        ColumnSourceBase {
            connection_id: &self.connection_id,
            database: self.database.as_deref(),
            namespace: self.namespace.as_deref(),
            table: &self.table,
        }
    }

    pub fn with_column<'a>(&'a self, column: &'a str) -> ColumnSource<'a> {
        self.base().with_column(column)
    }
}

impl From<ColumnSourceBase<'_>> for OwnedColumnSource {
    fn from(source: ColumnSourceBase<'_>) -> Self {
        Self {
            connection_id: source.connection_id.to_owned(),
            database: source.database.map(str::to_owned),
            namespace: source.namespace.map(str::to_owned),
            table: source.table.to_owned(),
        }
    }
}

/// The column context a plan is prepared for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationColumnContext<'a> {
    pub column_name: &'a str,
    pub database_type_name: Option<&'a str>,
    pub semantic_kind: SemanticKind,
    pub source: Option<ColumnSource<'a>>,
}

/// The environment snapshot (no implicit machine defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationEnvironment<'a> {
    pub locale: &'a str,
    pub local_time_zone: &'a str,
}

/// The presentation result: text output, or an explicit fallback (illegal
/// values fall back; they are not extension errors).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentationResult {
    Text {
        text: String,
        interpretation: Option<String>,
    },
    Unchanged {
        reason: Option<String>,
    },
}

impl PresentationResult {
    /// React's `unchanged(reason)` helper.
    pub fn unchanged(reason: &str) -> Self {
        PresentationResult::Unchanged {
            reason: Some(reason.to_string()),
        }
    }
}

/// A pathed config-validation problem (path points into the JSON input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigValidationProblem {
    pub path: String,
    pub message: String,
}

impl ConfigValidationProblem {
    pub(super) fn new(path: &str, message: &str) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

/// The problems sentence every refused save and invalid preview row shows:
/// `path: message; path: message`. The three headline sites (settings save,
/// rule save, column preview) all append it after their own localized lead.
pub fn problems_summary(problems: &[ConfigValidationProblem]) -> String {
    problems
        .iter()
        .map(|problem| format!("{}: {}", problem.path, problem.message))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The validate-config contract: the validated JSON-serializable config on
/// success; every pathed problem on failure — never a panic, never a
/// partial config.
#[derive(Debug, PartialEq)]
pub enum ConfigValidationResult {
    Ok(serde_json::Value),
    Err(Vec<ConfigValidationProblem>),
}

/// A validated, versioned config snapshot. `config_version` must equal the
/// contribution's declared version.
#[derive(Clone, Debug, PartialEq)]
pub struct VersionedPresentationConfig {
    pub config_version: u32,
    pub config: serde_json::Value,
}

/// A table-column override (design §5): only the display mode; `custom`'s
/// options are raw JSON the target renderer validates.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum ColumnPresentationOverride {
    Inherit,
    Raw,
    Custom {
        #[serde(rename = "rendererId")]
        renderer_id: String,
        options: serde_json::Value,
    },
}

impl ColumnPresentationOverride {
    /// Canonical persisted shape shared by the editor and the renderer.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!(self)
    }
}

/// `prepare`'s input: an immutable snapshot the host assembles.
#[derive(Clone, Copy, Debug)]
pub struct PresentationPrepareInput<'a> {
    pub config: &'a VersionedPresentationConfig,
    pub column_override: Option<&'a ColumnPresentationOverride>,
    pub column: PresentationColumnContext<'a>,
    pub environment: PresentationEnvironment<'a>,
}

/// The process-internal presenter `prepare` produces (never persisted).
pub trait PreparedPresentation {
    fn present(&self, value: &serde_json::Value) -> PresentationResult;
}

/// A field-presentation contribution. The id follows
/// `provider.presenter` (e.g. `datazen.timestamp`).
pub trait ValuePresentationContribution {
    fn id(&self) -> &str;
    fn config_version(&self) -> u32;
    fn validate_config(&self, input: &serde_json::Value) -> ConfigValidationResult;
    fn prepare(&self, input: &PresentationPrepareInput<'_>) -> Box<dyn PreparedPresentation>;
}
