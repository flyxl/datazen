//! Preview plan: DDL (IR) + write plan summary.

use std::collections::HashMap;

use datazen_driver_api::TableSchema;

use crate::migration::data_transfer::transfer::adapter::{SyncSourceAdapter, SyncTargetAdapter};
use crate::migration::data_transfer::transfer::pairing::SyncPairing;

use super::error::TransferError;
use super::model::{
    DdlPreviewItem, TableInspectResult, TableMappingStatus, TransferJob, TransferMode,
    TransferPreview, WriteMode, WritePlanItem,
};
use super::structure::{mapped_create_ddl, table_mapping_for, target_relation_ref};

/// Optional IR adapters for real DDL generation and execute eligibility.
pub struct TransferPreviewAdapters<'a> {
    pub src_adapter: &'a dyn SyncSourceAdapter,
    pub tgt_adapter: &'a dyn SyncTargetAdapter,
}

pub fn build_preview(
    job: &TransferJob,
    inspected: &[TableInspectResult],
    pairing: &SyncPairing,
    source_schemas: &HashMap<String, TableSchema>,
    target_read_only_ok: bool,
    adapters: Option<TransferPreviewAdapters<'_>>,
) -> Result<TransferPreview, TransferError> {
    job.options.validate()?;

    let mut warnings = vec!["Data writes use a transaction per table. Completed DDL remains applied on cancellation or data failure; commit/rollback failures have unknown outcomes.".into()];
    let mut ddl = Vec::new();
    let mut write_plans = Vec::new();
    let mut block_reason: Option<String> = None;

    let needs_data = matches!(
        job.mode,
        TransferMode::Data | TransferMode::StructureAndData
    );
    let needs_structure = matches!(
        job.mode,
        TransferMode::Structure | TransferMode::StructureAndData
    );
    let adapters_available = adapters.is_some();
    let ir_pairing = matches!(pairing, SyncPairing::Ir);

    if job.write_mode.is_destructive() && !job.options.confirmed_destructive {
        block_reason = Some(
            "destructive write mode requires explicit confirmation (confirmedDestructive)".into(),
        );
    }

    if (needs_structure || job.write_mode == WriteMode::DropCreateInsert)
        && (ir_pairing || inspected.iter().any(|t| t.enabled && t.create_new))
        && !adapters_available
    {
        block_reason.get_or_insert_with(|| {
            "IR sync adapters are required for structure or drop+create operations".into()
        });
    }

    if let Some(adapters) = &adapters {
        super::structure::validate_transfer_column_types(
            job,
            inspected,
            source_schemas,
            adapters.src_adapter,
            adapters.tgt_adapter,
        )?;
    }

    for table in inspected.iter().filter(|t| t.enabled) {
        if table.status == TableMappingStatus::Incompatible {
            block_reason.get_or_insert_with(|| {
                format!(
                    "table {} is incompatible: {}",
                    table.source_table,
                    table.incompatible_reason.clone().unwrap_or_default()
                )
            });
            continue;
        }

        let table_mapping = table_mapping_for(job, &table.source_table);
        if job.options.use_target_default_collation
            && (needs_structure || job.write_mode == WriteMode::DropCreateInsert)
        {
            warnings.push(format!(
                "Table '{}' will use the target database's default character set and collation. Text ordering, case/accent comparisons, and unique-index behavior may differ from the source.",
                table.target_table
            ));
        }

        // Resolve once, using the same renderer as both execution paths, but
        // only for operations that actually create structure. In particular,
        // Data + Insert into an existing table must not be blocked by source
        // DDL properties (collation, comments, generated columns, etc.) that
        // are irrelevant to the data-only write. DropCreateInsert is itself a
        // structure operation even when selected with Data mode.
        let create_sql = if needs_structure || job.write_mode == WriteMode::DropCreateInsert {
            match (&adapters, source_schemas.get(&table.source_table)) {
                (Some(adapters), Some(schema)) => Some(mapped_create_ddl(
                    adapters.src_adapter,
                    adapters.tgt_adapter,
                    schema,
                    table,
                    job,
                )?),
                _ => None,
            }
        } else {
            None
        };
        let create_ddl_for_table = |_source_table: &str, _target_table: &str| create_sql.clone();

        if needs_structure && table.create_new {
            if let Some(override_ddl) = table_mapping
                .and_then(|m| m.ddl_override.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                ddl.push(DdlPreviewItem {
                    source_table: table.source_table.clone(),
                    target_table: table.target_table.clone(),
                    ddl: override_ddl.to_string(),
                    kind: super::model::DdlPreviewKind::Table,
                    depends_on: Vec::new(),
                });
            } else if let Some(ddl_sql) =
                create_ddl_for_table(&table.source_table, &table.target_table)
            {
                ddl.push(DdlPreviewItem {
                    source_table: table.source_table.clone(),
                    target_table: table.target_table.clone(),
                    ddl: ddl_sql,
                    kind: super::model::DdlPreviewKind::Table,
                    depends_on: Vec::new(),
                });
            } else if let Some(schema) = source_schemas.get(&table.source_table) {
                warnings.push(format!(
                    "CREATE TABLE for '{}' requires IR adapters at execute time",
                    table.target_table
                ));
                ddl.push(DdlPreviewItem {
                    source_table: table.source_table.clone(),
                    target_table: table.target_table.clone(),
                    ddl: format!(
                        "-- CREATE TABLE {} (from source schema; IR DDL at execute)\n-- columns: {}",
                        table.target_table,
                        schema
                            .columns
                            .iter()
                            .map(|c| format!("{} {}", c.name, c.data_type))
                            .collect::<Vec<_>>()
                        .join(", ")
                    ),
                    kind: super::model::DdlPreviewKind::Table,
                    depends_on: Vec::new(),
                });
            }
        }

        if needs_data {
            if table.create_new && !needs_structure {
                block_reason.get_or_insert_with(|| {
                    format!(
                        "data transfer to new table '{}' requires structure step first",
                        table.target_table
                    )
                });
                continue;
            }

            if !matches!(
                table.status,
                TableMappingStatus::Matched | TableMappingStatus::CreateNew
            ) {
                continue;
            }

            let active_cols: Vec<_> = table
                .column_mappings
                .iter()
                .filter(|c| !c.skip)
                .cloned()
                .collect();
            if active_cols.is_empty() && table.status == TableMappingStatus::Matched {
                block_reason.get_or_insert_with(|| {
                    format!("no column mappings for table '{}'", table.source_table)
                });
                continue;
            }

            let mut preamble = Vec::new();
            match job.write_mode {
                WriteMode::Insert => {}
                WriteMode::TruncateInsert => {
                    if let Some(adapters) = &adapters {
                        preamble.push(format!(
                            "TRUNCATE TABLE {}",
                            target_relation_ref(job, &table.target_table, adapters.tgt_adapter)
                        ));
                    } else {
                        preamble.push(format!("TRUNCATE TABLE {}", table.target_table));
                    }
                }
                WriteMode::DropCreateInsert => {
                    if let Some(adapters) = &adapters {
                        preamble.push(format!(
                            "DROP TABLE IF EXISTS {}",
                            target_relation_ref(job, &table.target_table, adapters.tgt_adapter)
                        ));
                        if let Some(create_sql) =
                            create_ddl_for_table(&table.source_table, &table.target_table)
                        {
                            preamble.push(create_sql);
                        }
                    } else {
                        preamble.push(format!("DROP TABLE IF EXISTS {}", table.target_table));
                        preamble.push(format!("CREATE TABLE {} (...)", table.target_table));
                    }
                }
            }

            write_plans.push(WritePlanItem {
                source_table: table.source_table.clone(),
                target_table: table.target_table.clone(),
                write_mode: job.write_mode,
                mapped_columns: active_cols,
                estimated_rows: if table_mapping.is_some_and(|mapping| {
                    mapping.source_filter.is_some() || mapping.recordset.is_some()
                }) {
                    // Inspection counts are intentionally unfiltered. Do not
                    // present them as an exact estimate for a scoped copy.
                    None
                } else {
                    table.source_row_count
                },
                preamble,
                source_filter_preview: table_mapping
                    .and_then(|mapping| mapping.source_filter.as_ref())
                    .and_then(|filter| filter.preview_where('"').ok().flatten()),
                recordset_preview: table_mapping
                    .and_then(|mapping| mapping.recordset.as_ref())
                    .and_then(|recordset| {
                        source_schemas.get(&table.source_table).and_then(|schema| {
                            super::recordset::preview_summary(schema, recordset, '"').ok()
                        })
                    }),
            });
        }
    }

    if needs_data && ir_pairing && !adapters_available {
        block_reason.get_or_insert_with(|| {
            "cross-family data execute requires IR sync adapters for both endpoints".into()
        });
    }

    let can_execute = block_reason.is_none()
        && target_read_only_ok
        && (needs_data || needs_structure)
        && inspected
            .iter()
            .any(|t| t.enabled && t.status != TableMappingStatus::Incompatible);

    Ok(TransferPreview {
        plan_id: String::new(),
        pairing_path: pairing.path_label().into(),
        mode: job.mode,
        write_mode: job.write_mode,
        ddl,
        write_plans,
        warnings,
        can_execute,
        block_reason,
    })
}

#[cfg(test)]
mod tests;
