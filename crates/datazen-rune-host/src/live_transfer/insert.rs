//! Common insert-only, single-table plan. Workers supply the verified endpoints
//! and any type adapters after checking their respective database capabilities.
use super::{live_transfer_scope, transfer_support::TransferObservation};
use datazen::migration::data_transfer::{
    column_ir_types_by_source, execute_transfer_data_with_write_observer,
    model::{ColumnMapping, Endpoint, TransferOptions},
    recordset::SourceScope,
    source_schema_to_target_ir, TableInspectResult, TableMapping, TransferJob, TransferMode,
    ValueFormatter, WriteMode,
};
use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, SyncSourceAdapter, SyncTargetAdapter, TableSchema,
};
use datazen_ui_api::native_transfer::{NativeTransferRequest, NativeTransferReview};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(super) fn insert_job(
    request: &NativeTransferRequest,
    source: Endpoint,
    target: Endpoint,
    source_table: &TableSchema,
    target_table: &TableSchema,
    options: TransferOptions,
) -> Result<TransferJob, String> {
    let mut seen_source = HashSet::new();
    let mut seen_target = HashSet::new();
    if request.columns.is_empty()
        || request.columns.iter().any(|(left, right)| {
            !seen_source.insert(left)
                || !seen_target.insert(right)
                || !source_table.columns.iter().any(|c| &c.name == left)
                || !target_table.columns.iter().any(|c| &c.name == right)
        })
    {
        return Err("Review the column mappings before transfer.".into());
    }
    let mut mapping = TableMapping::auto(request.source.table.clone());
    mapping.target_table = request.target.table.clone();
    mapping.column_mappings = request
        .columns
        .iter()
        .map(|(left, right)| ColumnMapping {
            source_column: left.clone(),
            target_column: right.clone(),
            skip: false,
            target_native_type: None,
        })
        .collect();
    live_transfer_scope::apply(&mut mapping, &request.source_selection)?;
    Ok(TransferJob {
        source,
        target: Some(target),
        sql_file_target: None,
        mode: TransferMode::Data,
        write_mode: WriteMode::Insert,
        tables: vec![mapping],
        options,
    })
}

/// A plan borrows the very connections whose schemas and identities were checked.
/// It cannot outlive these handles or execute against a different pair.
pub(super) struct Plan<'a> {
    pub(super) source: (&'a dyn DatabaseDriver, &'a ConnectionHandle),
    pub(super) target: (&'a dyn DatabaseDriver, &'a ConnectionHandle),
    pub(super) failed: &'static str,
    pub(super) job: TransferJob,
    pub(super) inspected: Vec<TableInspectResult>,
    pub(super) source_schemas: HashMap<String, TableSchema>,
    pub(super) fingerprint: String,
    pub(super) scope: SourceScope,
    pub(super) adapters: Option<(Arc<dyn SyncSourceAdapter>, Arc<dyn SyncTargetAdapter>)>,
}

impl Plan<'_> {
    pub(super) async fn review(self) -> Result<NativeTransferReview, String> {
        let (driver, source) = self.source;
        let source_selection = live_transfer_scope::summarize(
            driver,
            source,
            &self.job.source,
            &self.job.tables[0],
            self.scope,
            self.inspected
                .first()
                .and_then(|table| table.source_row_count),
        )
        .await?;
        Ok(NativeTransferReview {
            fingerprint: self.fingerprint,
            source_selection,
        })
    }

    pub(super) async fn execute(
        self,
        observation: &mut TransferObservation,
    ) -> Result<u64, String> {
        let (source, sh) = self.source;
        let (target, th) = self.target;
        let ir_types;
        let formatter = if let Some((src, tgt)) = &self.adapters {
            let mapping = &self.job.tables[0];
            let schema = self
                .source_schemas
                .get(&mapping.source_table)
                .ok_or("Source table structure is unavailable.")?;
            let ir = source_schema_to_target_ir(src.as_ref(), schema, None, &mapping.target_table);
            ir_types =
                HashMap::from([(mapping.source_table.clone(), column_ir_types_by_source(&ir))]);
            ValueFormatter::Ir {
                tgt_adapter: tgt.as_ref(),
                source_column_ir_types: &ir_types,
            }
        } else {
            ValueFormatter::SameFamily
        };
        let result = execute_transfer_data_with_write_observer(
            source,
            sh,
            target,
            th,
            &self.job,
            &self.inspected,
            &self.source_schemas,
            &formatter,
            None,
            false,
            None,
            None,
            Some(observation.write_observer()),
        )
        .await
        .map_err(|_| self.failed)?;
        observation.observe(result)
    }
}
