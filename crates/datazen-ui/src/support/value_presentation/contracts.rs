
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSource<'a> {
    pub connection_id: &'a str,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: &'a str,
    pub column: &'a str,
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationColumnContext<'a> {
    pub column_name: &'a str,
    pub database_type_name: Option<&'a str>,
    pub semantic_kind: SemanticKind,
    pub source: Option<ColumnSource<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationEnvironment<'a> {
    pub locale: &'a str,
    pub local_time_zone: &'a str,
}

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
    pub fn unchanged(reason: &str) -> Self {
        PresentationResult::Unchanged {
            reason: Some(reason.to_string()),
        }
    }
}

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

pub fn problems_summary(problems: &[ConfigValidationProblem]) -> String {
    problems
        .iter()
        .map(|problem| format!("{}: {}", problem.path, problem.message))
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Debug, PartialEq)]
pub enum ConfigValidationResult {
    Ok(serde_json::Value),
    Err(Vec<ConfigValidationProblem>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionedPresentationConfig {
    pub config_version: u32,
    pub config: serde_json::Value,
}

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
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!(self)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PresentationPrepareInput<'a> {
    pub config: &'a VersionedPresentationConfig,
    pub column_override: Option<&'a ColumnPresentationOverride>,
    pub column: PresentationColumnContext<'a>,
    pub environment: PresentationEnvironment<'a>,
}

pub trait PreparedPresentation {
    fn present(&self, value: &serde_json::Value) -> PresentationResult;
}

pub trait ValuePresentationContribution {
    fn id(&self) -> &str;
    fn config_version(&self) -> u32;
    fn validate_config(&self, input: &serde_json::Value) -> ConfigValidationResult;
    fn prepare(&self, input: &PresentationPrepareInput<'_>) -> Box<dyn PreparedPresentation>;
}
