//! Hard gates before Compare: identical structure + identical PRIMARY KEY.

use datazen_driver_api::{TableSchema, TableType};
use serde::{Deserialize, Serialize};

use super::error::DataSyncError;
use super::types_eq::types_equivalent;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompatCode {
    NotBaseTable,
    MissingPrimaryKey,
    PrimaryKeyMismatch,
    ColumnMissing,
    ColumnExtra,
    TypeMismatch,
    NullabilityMismatch,
    WriteabilityMismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompatIssue {
    pub code: CompatCode,
    pub message: String,
    pub column: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GateVerdict {
    Compatible { primary_key: Vec<String> },
    Incompatible { issues: Vec<CompatIssue> },
}

impl GateVerdict {
    pub fn is_compatible(&self) -> bool {
        matches!(self, Self::Compatible { .. })
    }

    pub fn reason_text(&self) -> String {
        match self {
            Self::Compatible { .. } => String::new(),
            Self::Incompatible { issues } => issues
                .iter()
                .map(|i| i.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        }
    }

    /// Shared structural classification for Core and native mapping inspection.
    pub fn into_incompatible_reason(self) -> Option<String> {
        (!self.is_compatible()).then(|| self.reason_text())
    }

    pub fn into_result(self) -> Result<Vec<String>, DataSyncError> {
        match self {
            Self::Compatible { primary_key } => Ok(primary_key),
            Self::Incompatible { issues } => Err(DataSyncError::incompatible(
                issues
                    .into_iter()
                    .map(|i| i.message)
                    .collect::<Vec<_>>()
                    .join("; "),
            )),
        }
    }
}

pub fn check_base_table(table_type: &TableType, side: &str, name: &str) -> Option<CompatIssue> {
    match table_type {
        TableType::Table => None,
        other => Some(CompatIssue {
            code: CompatCode::NotBaseTable,
            column: None,
            message: format!("{side} '{name}' is {other:?}, not a base table"),
        }),
    }
}

pub fn check_table_gate(family: &str, source: &TableSchema, target: &TableSchema) -> GateVerdict {
    let mut issues = Vec::new();

    let src_pk = source.effective_primary_keys();
    let tgt_pk = target.effective_primary_keys();

    if src_pk.is_empty() || tgt_pk.is_empty() {
        issues.push(CompatIssue {
            code: CompatCode::MissingPrimaryKey,
            column: None,
            message: format!(
                "both tables must have a PRIMARY KEY (source pk={src_pk:?}, target pk={tgt_pk:?})"
            ),
        });
    } else if src_pk != tgt_pk {
        issues.push(CompatIssue {
            code: CompatCode::PrimaryKeyMismatch,
            column: None,
            message: format!(
                "primary key columns/order must match (source={src_pk:?}, target={tgt_pk:?})"
            ),
        });
    }

    let src_names: Vec<&str> = source.columns.iter().map(|c| c.name.as_str()).collect();
    let tgt_names: Vec<&str> = target.columns.iter().map(|c| c.name.as_str()).collect();

    for name in &src_names {
        if !tgt_names.iter().any(|t| t == name) {
            issues.push(CompatIssue {
                code: CompatCode::ColumnMissing,
                column: Some((*name).to_string()),
                message: format!("column '{name}' exists on source but not on target"),
            });
        }
    }
    for name in &tgt_names {
        if !src_names.iter().any(|s| s == name) {
            issues.push(CompatIssue {
                code: CompatCode::ColumnExtra,
                column: Some((*name).to_string()),
                message: format!("column '{name}' exists on target but not on source"),
            });
        }
    }

    for src_col in &source.columns {
        if let Some(tgt_col) = target.columns.iter().find(|c| c.name == src_col.name) {
            if !types_equivalent(family, &src_col.data_type, &tgt_col.data_type) {
                issues.push(CompatIssue {
                    code: CompatCode::TypeMismatch,
                    column: Some(src_col.name.clone()),
                    message: format!(
                        "column '{}' type mismatch ({} vs {})",
                        src_col.name, src_col.data_type, tgt_col.data_type
                    ),
                });
            }
            if src_col.nullable != tgt_col.nullable {
                issues.push(CompatIssue {
                    code: CompatCode::NullabilityMismatch,
                    column: Some(src_col.name.clone()),
                    message: format!(
                        "column '{}' nullability mismatch (source={} target={})",
                        src_col.name, src_col.nullable, tgt_col.nullable
                    ),
                });
            }
            // SQL Server identity columns affect which DML operations can
            // write a value. Treat a source/target mismatch as a hard gate;
            // otherwise the preview could contain a write that only fails
            // after the apply transaction has started.
            if family == "sqlserver" && src_col.is_auto_increment != tgt_col.is_auto_increment {
                issues.push(CompatIssue {
                    code: CompatCode::WriteabilityMismatch,
                    column: Some(src_col.name.clone()),
                    message: format!(
                        "column '{}' has different SQL Server identity/writeability attributes (source={} target={})",
                        src_col.name, src_col.is_auto_increment, tgt_col.is_auto_increment
                    ),
                });
            }
            if family == "sqlserver"
                && (src_col.is_auto_increment || tgt_col.is_auto_increment)
                && (!src_pk.iter().any(|pk| pk == &src_col.name)
                    || !tgt_pk.iter().any(|pk| pk == &tgt_col.name))
            {
                issues.push(CompatIssue {
                    code: CompatCode::WriteabilityMismatch,
                    column: Some(src_col.name.clone()),
                    message: format!(
                        "SQL Server identity column '{}' must be part of the matching primary key; non-key identity columns cannot be safely synchronized",
                        src_col.name
                    ),
                });
            }
        }
    }

    if issues.is_empty() {
        GateVerdict::Compatible {
            primary_key: src_pk,
        }
    } else {
        GateVerdict::Incompatible { issues }
    }
}

#[cfg(test)]
mod tests;
