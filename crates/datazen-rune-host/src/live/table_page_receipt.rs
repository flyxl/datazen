//! One accepted table read owns the typed rows used for export and exact
//! copied edit proof. Both consumers share its physical attachment and target;
//! the Host only resolves the attachment, while Core proves cell identities.
use std::{
    collections::HashSet,
    sync::{Mutex, MutexGuard},
};

use datazen::{
    table_browsing::api::NativeRowProvenance,
    table_editing::{primitive_page::PrimitivePageIdentity, PendingRowChange},
};
use datazen_driver_api::filters::SortCondition;
use datazen_ui_api::{native_grid_export::Page, CellEditBatch};

use super::{
    bound_structure, live_table_targets::TableTarget, Cell, FilterCondition, LiveSession,
    NativeTableDefaultOrder, QueuedSqlAdmission, RowChangeTableContext,
};

pub(super) const STALE: &str = "The displayed table page is no longer available.";

pub(super) struct Receipt {
    pub owner: Page,
    pub admission: QueuedSqlAdmission,
    pub context: RowChangeTableContext,
    pub filters: Option<Vec<FilterCondition>>,
    pub sorts: Option<Vec<SortCondition>>,
    pub order: NativeTableDefaultOrder,
    pub headers: Vec<String>,
    pub declarations: Vec<String>,
    pub primary_keys: Vec<String>,
    pub provenance: NativeRowProvenance,
    pub schema_matches_page: bool,
    pub page: u32,
    pub page_size: u32,
    pub rows: Vec<Vec<Option<Cell>>>,
}

impl Receipt {
    fn matches_target(&self, session: &LiveSession, target: &TableTarget) -> bool {
        session.connection.as_deref() == Some(self.owner.connection.as_str())
            && session.generation == self.owner.session
            && self.context.database.as_deref() == Some(target.database.as_str())
            && self.context.schema == target.schema
            && self.admission.matches_session(session)
    }

    pub(super) fn current<'a>(
        &self,
        live: &'a Mutex<LiveSession>,
    ) -> Result<(MutexGuard<'a, LiveSession>, TableTarget), &'static str> {
        let session = live
            .lock()
            .map_err(|_| "The table data export worker is unavailable.")?;
        let target = match &self.owner.bound {
            Some(bound) => bound_structure::resolve(bound, &session).ok_or(STALE)?,
            None => session
                .table_targets
                .resolve(&self.owner.table)
                .map_err(|_| STALE)?,
        };
        if !self.matches_target(&session, &target) {
            return Err(STALE);
        }
        Ok((session, target))
    }

    pub(super) fn primitive_identity(&self) -> Option<PrimitivePageIdentity<'_>> {
        if self.owner.bound.is_some()
            || self.provenance != NativeRowProvenance::DriverTyped
            || !self.schema_matches_page
            || !matches!(&self.admission, QueuedSqlAdmission::ExactSql(Some(_)))
        {
            return None;
        }
        PrimitivePageIdentity::prove(
            &self.headers,
            &self.declarations,
            &self.primary_keys,
            &self.rows,
        )
    }

    /// Strict copied drafts must name the same read generation, physical
    /// attachment, actual table target and page. No fallback to a stale
    /// export receipt, a different relation, or the legacy textual projection.
    pub(super) fn exact_text_changes(
        &self,
        session: &LiveSession,
        target: &TableTarget,
        admission: &QueuedSqlAdmission,
        generation: u32,
        batch: &CellEditBatch,
    ) -> Result<Vec<PendingRowChange>, String> {
        if !batch.requires_typed_page
            || !matches!(admission, QueuedSqlAdmission::ExactSql(Some(_)))
            || !admission.matches_session(session)
            || !self.matches_target(session, target)
            || session.read_only
            || self.owner.generation != generation
            || self.owner.table != batch.table
            || self.context.table != batch.table
            || self.page != batch.page
            || self.page_size != batch.page_size
            || batch.rows.is_empty()
        {
            return Err(STALE.into());
        }
        let proof = self.primitive_identity().ok_or(STALE)?;
        let mut seen = HashSet::with_capacity(batch.rows.len());
        batch
            .rows
            .iter()
            .map(|row| {
                if row.delete_originals.is_some()
                    || !row.binary_changes.is_empty()
                    || !seen.insert(row.index)
                {
                    return Err(
                        "Copied edits must be committed separately from other unproven changes."
                            .into(),
                    );
                }
                proof
                    .text_change(row.index as usize, &row.identity, &row.changes)
                    .map_err(|error| error.to_string())
            })
            .collect()
    }
}
