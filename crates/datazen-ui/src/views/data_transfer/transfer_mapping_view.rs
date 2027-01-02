

use super::column_mapping_row::TransferColumnMapping;
use super::recordset_editor::TransferRecordset;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum TransferMappingStatus {
        #[default]
        Matched => "MATCHED",
        CreateNew => "CREATE_NEW",
        UnmappedSource => "UNMAPPED_SOURCE",
        UnmappedTarget => "UNMAPPED_TARGET",
        Disabled => "DISABLED",
        Incompatible => "INCOMPATIBLE",
    }
    pub fn spelling;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferTableVm {
    pub source_table: String,
    pub target_table: String,
    pub status: TransferMappingStatus,
    pub create_new: bool,
    pub enabled: bool,
    pub column_mappings: Vec<TransferColumnMapping>,
    pub source_columns: Option<Vec<String>>,
    pub target_columns: Option<Vec<String>>,
    pub source_column_types: Vec<(String, String)>,
    pub source_primary_keys: Option<Vec<String>>,
    pub recordset: Option<TransferRecordset>,
}

impl TransferTableVm {
    pub fn source_type(&self, column: &str) -> Option<&str> {
        self.source_column_types
            .iter()
            .find(|(name, _)| name == column)
            .map(|(_, ty)| ty.as_str())
    }

    pub fn auto_match_sources(&self, mappings: &[TransferColumnMapping]) -> Vec<String> {
        match &self.source_columns {
            Some(columns) => columns.clone(),
            None => mappings.iter().map(|m| m.source_column.clone()).collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnMappingTablePatch {
    pub target_table: Option<String>,
    pub create_new: Option<bool>,
    pub column_mappings: Option<Vec<TransferColumnMapping>>,
    pub recordset: Option<Option<TransferRecordset>>,
}

impl ColumnMappingTablePatch {
    pub fn apply_to(&self, table: &mut TransferTableVm) {
        if let Some(target_table) = &self.target_table {
            table.target_table = target_table.clone();
        }
        if let Some(create_new) = self.create_new {
            table.create_new = create_new;
        }
        if let Some(column_mappings) = &self.column_mappings {
            table.column_mappings = column_mappings.clone();
        }
        if let Some(recordset) = &self.recordset {
            table.recordset = recordset.clone();
        }
    }
}

pub fn show_target_type(structure_mode: bool, table: &TransferTableVm) -> bool {
    structure_mode && table.create_new
}


pub fn normalize_column_mappings(table: &TransferTableVm) -> Vec<TransferColumnMapping> {
    let source_columns = match &table.source_columns {
        Some(columns) => columns.clone(),
        None => {
            let mut seen: Vec<String> = Vec::new();
            for mapping in &table.column_mappings {
                if !seen.contains(&mapping.source_column) {
                    seen.push(mapping.source_column.clone());
                }
            }
            seen
        }
    };
    source_columns
        .iter()
        .map(|source_column| {
            table
                .column_mappings
                .iter()
                .rev()
                .find(|m| &m.source_column == source_column)
                .cloned()
                .unwrap_or(TransferColumnMapping {
                    source_column: source_column.clone(),
                    target_column: String::new(),
                    skip: true,
                    target_native_type: None,
                })
        })
        .collect()
}

pub fn auto_match_column_mappings(
    source_columns: &[String],
    target_columns: &[String],
    existing: &[TransferColumnMapping],
) -> Vec<TransferColumnMapping> {
    source_columns
        .iter()
        .map(|source_column| {
            let matched = target_columns.iter().any(|c| c == source_column);
            let prev = existing
                .iter()
                .rev()
                .find(|m| &m.source_column == source_column);
            TransferColumnMapping {
                source_column: source_column.clone(),
                target_column: if matched {
                    source_column.clone()
                } else {
                    String::new()
                },
                skip: !matched,
                target_native_type: prev.and_then(|m| m.target_native_type.clone()),
            }
        })
        .collect()
}

pub fn clear_unmapped_column_mappings(
    mappings: &[TransferColumnMapping],
) -> Vec<TransferColumnMapping> {
    mappings
        .iter()
        .map(|m| {
            if m.target_column.trim().is_empty() {
                TransferColumnMapping {
                    target_column: String::new(),
                    skip: true,
                    ..m.clone()
                }
            } else {
                m.clone()
            }
        })
        .collect()
}

pub fn unmapped_target_columns(table: &TransferTableVm) -> Vec<String> {
    if table.create_new {
        return Vec::new();
    }
    let Some(target_columns) = &table.target_columns else {
        return Vec::new();
    };
    if target_columns.is_empty() {
        return Vec::new();
    }
    let used: Vec<&str> = table
        .column_mappings
        .iter()
        .filter(|m| !m.skip && !m.target_column.is_empty())
        .map(|m| m.target_column.as_str())
        .collect();
    target_columns
        .iter()
        .filter(|col| !used.contains(&col.as_str()))
        .cloned()
        .collect()
}


fn table_has_active_mappings(table: &TransferTableVm) -> bool {
    normalize_column_mappings(table)
        .iter()
        .any(|m| !m.skip && !m.target_column.trim().is_empty())
}

fn row_clears_gate(row: &TransferTableVm) -> bool {
    if !row.enabled {
        return false;
    }
    if row.create_new && row.target_table.trim().is_empty() {
        return false;
    }
    table_has_active_mappings(row)
}

pub fn mapping_gate_allows_advance(rows: &[TransferTableVm]) -> bool {
    rows.iter().any(row_clears_gate)
}

pub fn mapping_gate_block_reason(rows: &[TransferTableVm]) -> Option<&'static str> {
    if rows.iter().any(row_clears_gate) {
        return None;
    }
    let blocked = rows
        .iter()
        .any(|row| row.enabled && row.create_new && table_has_active_mappings(row));
    if blocked {
        Some("transfer.mapping.targetNameRequired")
    } else {
        None
    }
}
