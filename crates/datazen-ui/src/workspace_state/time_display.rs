//! The optional Time Display read is separate from ordinary Refresh. No
//! compatibility metadata requests, fallbacks, or renderer setters occur here.
use datazen_ui_api::{
    native_navigator_objects::Attachment,
    native_table_time_display::{Ack, Candidate, Delivery, Owner},
    NativeTablePage, NativeTableRowCount,
};
use std::time::Duration;

use super::{AppState, Section, TablePageSizeOwner, TableView};
use crate::data_grid::temporal_paint::AcceptedPaint;

#[derive(Default)]
pub(crate) struct TimeDisplayRead {
    raw_pending: Option<RawRequest>,
    raw_seed: Option<RawSeed>,
    scoped_pending: Option<ScopedRead>,
    consumed_generation: Option<u32>,
    last_reserved: u32,
    scoped_failed: bool,
    view_epoch: u64,
}

struct ScopedRead {
    candidate: Candidate,
    deadline: Option<f64>,
    staged: Option<StagedPage>,
}

struct StagedPage {
    ack: Ack,
    page: NativeTablePage,
    paint: AcceptedPaint,
}

struct RawRequest {
    owner: TablePageSizeOwner,
    attachment: Attachment,
    read: u32,
    page_size: u32,
}

struct RawSeed {
    request: RawRequest,
    primary_key: String,
}

fn known_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 256 && !name.contains('\0')
}

fn raw_page_key(page: &NativeTablePage, table: &str, size: u32) -> Option<String> {
    let read = &page.page;
    let [key] = read.primary_key.as_slice() else {
        return None;
    };
    (read.table == table
        && read.page == 0
        && read.page_size == size
        && read.read_only.is_some()
        && read.sort.is_none()
        && read.filter.is_none()
        && read.rows.len() <= size as usize
        && read.columns.iter().filter(|name| *name == key).count() == 1
        && matches!(page.row_count, NativeTableRowCount::Exact(_))
        && known_name(key))
    .then(|| key.clone())
}

impl AppState {
    pub(super) fn clear_time_display_read(&mut self) {
        self.retire_pending_table_time_display();
        let last_reserved = self.time_display_read.last_reserved;
        let view_epoch = self.time_display_read.view_epoch;
        self.time_display_read = TimeDisplayRead {
            last_reserved,
            view_epoch,
            ..Default::default()
        };
        self.grid.time_display_accepted = None;
    }

    pub(super) fn next_available_table_read_generation(&self) -> Option<u32> {
        self.read_generation
            .max(self.time_display_read.last_reserved)
            .checked_add(1)
    }

    fn retire_pending_table_time_display(&mut self) -> bool {
        let Some(pending) = self.time_display_read.scoped_pending.take() else {
            return false;
        };
        self.withdraw_table_time_display(&pending.candidate);
        true
    }

    pub(crate) fn retire_table_time_display_route(&mut self) {
        let lane = &mut self.time_display_read;
        lane.view_epoch = lane.view_epoch.wrapping_add(1);
        lane.scoped_failed = false;
        self.retire_pending_table_time_display();
    }

    fn withdraw_table_time_display(&mut self, candidate: &Candidate) {
        if self.table_loading == Some(candidate.owner.read_generation) {
            self.table_loading = None;
        }
        self.desktop.retire_native_table_time_display(candidate);
    }

    /// Route transitions retire a pending receipt even if its tab happens to
    /// be selected again before the worker responds. Actual delivery also
    /// checks the full owner independently.
    fn retire_stale_table_time_display(&mut self) -> bool {
        let stale = self
            .time_display_read
            .scoped_pending
            .as_ref()
            .is_some_and(|pending| {
                let candidate = &pending.candidate;
                !self.pending_time_display_route_is_current(candidate)
                    || self
                        .desktop
                        .native_table_time_display_context()
                        .is_some_and(|current| current != candidate.owner.context)
            });
        // A protected verification in progress can temporarily provide no
        // snapshot. That does not authorize paint or installation; wait for
        // exact confirmation, an affirmative mismatch, or the deadline.
        if stale {
            self.retire_table_time_display_route();
        }
        stale
    }

    pub(crate) fn poll_table_time_display(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let dirty = self.retire_stale_table_time_display();
        let Some(pending) = self.time_display_read.scoped_pending.as_mut() else {
            return dirty;
        };
        let timeout = if pending.staged.is_some() { 5.0 } else { 15.0 };
        let deadline = *pending.deadline.get_or_insert(now + timeout);
        if now >= deadline {
            let pending = self
                .time_display_read
                .scoped_pending
                .take()
                .expect("timed-out scoped read");
            self.reject_time_display(&pending.candidate);
            return true;
        }
        tx.wake_after(Duration::from_secs_f64((deadline - now).min(0.04)));
        dirty
    }

    fn ordinary_time_display_context_matches(
        &self,
        owner: &TablePageSizeOwner,
        attachment: &Attachment,
        size: u32,
    ) -> bool {
        self.active == Section::Workspace
            && self.table_view == TableView::Data
            && self.connect_loading.is_none()
            && self.commit_loading.is_none()
            && !self.database_row_er_foreground()
            && self.table_page == 0
            && self.filter.is_none()
            && self.effective_structured_filter().is_empty()
            && self.manual_sort_for_table(&owner.table).is_none()
            && self.effective_table_page_size(&owner.table) == size
            && crate::constants::PAGE_SIZE_OPTIONS.contains(&size)
            && self.table_page_size_owner(&owner.table).as_ref() == Some(owner)
            && self.is_canonical_file_engine(&attachment.engine)
            && attachment.connection == owner.connection
            && attachment.generation == owner.session
            && attachment.default_database.as_deref() == Some(owner.database.as_str())
            && known_name(&attachment.attachment_token)
            && known_name(&owner.table)
            && known_name(&owner.database)
            && known_name(&owner.schema)
            && self.desktop.native_navigator_objects_attachment().as_ref() == Some(attachment)
    }

    pub(super) fn capture_time_display_raw(
        &mut self,
        owner: &TablePageSizeOwner,
        read: u32,
        page_size: u32,
    ) {
        let Some(attachment) = self.desktop.native_navigator_objects_attachment() else {
            return;
        };
        if self.ordinary_time_display_context_matches(owner, &attachment, page_size) {
            self.time_display_read.raw_pending = Some(RawRequest {
                owner: owner.clone(),
                attachment,
                read,
                page_size,
            });
        }
    }

    pub(super) fn invalidate_time_display_seed(&mut self) {
        self.time_display_read.raw_seed = None;
    }

    pub(super) fn capture_accepted_time_display_raw(&mut self, read: u32, page: &NativeTablePage) {
        if self
            .time_display_read
            .raw_pending
            .as_ref()
            .is_none_or(|request| request.read != read)
        {
            return;
        }
        let request = self
            .time_display_read
            .raw_pending
            .take()
            .expect("matched raw scope");
        if self.table_page_size_control_owner()
            != Some((request.owner.tab, request.owner.session, read))
            || !self.ordinary_time_display_context_matches(
                &request.owner,
                &request.attachment,
                request.page_size,
            )
        {
            return;
        }
        if let Some(primary_key) = raw_page_key(page, &request.owner.table, request.page_size) {
            self.time_display_read.raw_seed = Some(RawSeed {
                request,
                primary_key,
            });
        }
    }

    fn time_display_candidate(&self) -> Option<Candidate> {
        if self.table_loading.is_some()
            || self.table_read_error.is_some()
            || self.grid.is_editing()
            || self.grid.dirty_cells() != 0
            || self.grid.is_editable()
        {
            return None;
        }
        let seed = self.time_display_read.raw_seed.as_ref()?;
        let request = &seed.request;
        let context = self.desktop.native_table_time_display_context()?;
        if self.table_page_size_control_owner()
            != Some((request.owner.tab, request.owner.session, request.read))
            || request.attachment != context.attachment
            || !self.ordinary_time_display_context_matches(
                &request.owner,
                &request.attachment,
                request.page_size,
            )
        {
            return None;
        }
        Some(Candidate {
            owner: Owner {
                context,
                ui_tab: request.owner.tab,
                read_generation: self.next_available_table_read_generation()?,
                catalog_database: request.owner.database.clone(),
                catalog_schema: request.owner.schema.clone(),
                // Requested origin, not inferred from the raw seed's visible
                // schema. The host must affirm actual physical main + absent
                // namespace during the isolated read.
                physical_database: "main".into(),
                physical_namespace: None,
                table: request.owner.table.clone(),
                page: 0,
                page_size: request.page_size,
            },
            prior_read_generation: request.read,
            primary_key: seed.primary_key.clone(),
        })
    }

    #[cfg(test)]
    pub(crate) fn can_request_table_time_display(&self) -> bool {
        self.time_display_candidate().is_some()
    }

    pub(crate) fn table_time_display_control(&self) -> Option<(u64, Candidate)> {
        Some((
            self.time_display_read.view_epoch,
            self.time_display_candidate()?,
        ))
    }

    pub(crate) fn request_table_time_display(&mut self, epoch: u64, candidate: &Candidate) {
        if self.time_display_read.view_epoch != epoch
            || self.time_display_candidate().as_ref() != Some(candidate)
        {
            return;
        }
        self.time_display_read.scoped_failed = false;
        // The dedicated button has no stock retry/fallback: an unsupported or
        // unqualified specialized read must not send another operation.
        if !self
            .desktop
            .begin_native_table_time_display(candidate.clone())
        {
            self.time_display_read.scoped_failed = true;
            return;
        }
        // Reserve a unique wire generation without replacing the published
        // raw page/owner. Only an accepted scoped read advances the raw page.
        self.time_display_read.last_reserved = candidate.owner.read_generation;
        self.table_loading = Some(candidate.owner.read_generation);
        self.time_display_read.scoped_pending = Some(ScopedRead {
            candidate: candidate.clone(),
            deadline: None,
            staged: None,
        });
    }

    fn time_display_owner_route_matches(&self, table: &TablePageSizeOwner, owner: &Owner) -> bool {
        owner.ui_tab == table.tab
            && owner.catalog_database == table.database
            && owner.catalog_schema == table.schema
            && owner.table == table.table
            && owner.physical_database == "main"
            && owner.physical_namespace.is_none()
            && owner.page == 0
            && self.ordinary_time_display_context_matches(
                table,
                &owner.context.attachment,
                owner.page_size,
            )
    }

    fn pending_time_display_route_is_current(&self, candidate: &Candidate) -> bool {
        self.table_loading == Some(candidate.owner.read_generation)
            && self.read_generation == candidate.prior_read_generation
            && self.table_read_error.is_none()
            && self.table_next_probe.is_none()
            && self.table_page_size_read.is_none()
            && !self.grid.is_editable()
            && !self.grid.is_editing()
            && self.grid.dirty_cells() == 0
            && self
                .table_page_size_owner(&candidate.owner.table)
                .is_some_and(|table| {
                    self.table_page_size_control_owner()
                        == Some((table.tab, table.session, candidate.prior_read_generation))
                        && self.time_display_owner_route_matches(&table, &candidate.owner)
                })
    }

    fn pending_time_display_is_current(&self, candidate: &Candidate) -> bool {
        self.pending_time_display_route_is_current(candidate)
            && self.desktop.native_table_time_display_context().as_ref()
                == Some(&candidate.owner.context)
    }

    pub(crate) fn table_time_display_failed(&self) -> bool {
        self.time_display_read.scoped_failed && self.time_display_candidate().is_some()
    }

    pub(crate) fn time_display_paint_is_current(&self) -> bool {
        let Some(paint) = self.grid.time_display_accepted.as_ref() else {
            return false;
        };
        let owner = &paint.owner;
        let Some(table) = self.table_page_size_owner(&owner.table) else {
            return false;
        };
        self.table_loading.is_none()
            && self.table_read_error.is_none()
            && self.table_page_size_control_owner()
                == Some((owner.ui_tab, table.session, owner.read_generation))
            && self.time_display_owner_route_matches(&table, owner)
            && self.desktop.native_table_time_display_context().as_ref() == Some(&owner.context)
    }

    fn take_expected_time_display(&mut self, generation: u32) -> Option<ScopedRead> {
        if self
            .time_display_read
            .scoped_pending
            .as_ref()
            .is_some_and(|pending| pending.candidate.owner.read_generation == generation)
        {
            return self.time_display_read.scoped_pending.take();
        }
        None
    }

    pub(super) fn ignore_duplicate_time_display_read(&self, generation: u32) -> bool {
        self.time_display_read.consumed_generation == Some(generation)
    }

    fn reject_time_display(&mut self, candidate: &Candidate) {
        self.time_display_read.scoped_failed =
            self.pending_time_display_route_is_current(candidate);
        self.withdraw_table_time_display(candidate);
    }

    /// A legacy/raw reply must not satisfy the scoped read even if it happens
    /// to carry the reserved wire generation.
    pub(super) fn reject_untyped_time_display(&mut self, generation: u32) -> bool {
        let Some(candidate) = self.take_expected_time_display(generation) else {
            return self
                .time_display_read
                .scoped_pending
                .as_ref()
                .is_some_and(|pending| generation == pending.candidate.prior_read_generation);
        };
        self.reject_time_display(&candidate.candidate);
        true
    }

    pub(super) fn deliver_table_time_display(
        &mut self,
        generation: u32,
        page: Result<NativeTablePage, String>,
        proof: Option<Delivery>,
    ) {
        if self
            .time_display_read
            .scoped_pending
            .as_ref()
            .is_some_and(|pending| pending.staged.is_some())
        {
            return;
        }
        let Some(mut pending) = self.take_expected_time_display(generation) else {
            return;
        };
        let candidate = &pending.candidate;
        let (page, proof) = match (page, proof) {
            (Ok(page), Some(proof)) if proof.owner == candidate.owner => (page, proof),
            _ => return self.reject_time_display(candidate),
        };
        if !self.pending_time_display_is_current(candidate)
            || raw_page_key(&page, &candidate.owner.table, candidate.owner.page_size).as_ref()
                != Some(&candidate.primary_key)
        {
            return self.reject_time_display(candidate);
        }
        let Some(paint) = AcceptedPaint::validate(&page, &proof) else {
            return self.reject_time_display(candidate);
        };

        // The exact page passed all local checks. Enqueue a one-shot ACK,
        // but keep every part of the page private until worker commitment.
        let ack = Ack {
            owner: candidate.owner.clone(),
            ticket: proof.ticket,
        };
        if !self.desktop.accept_native_table_time_display(ack.clone()) {
            return self.reject_time_display(candidate);
        }
        pending.staged = Some(StagedPage { ack, page, paint });
        pending.deadline = None;
        self.time_display_read.scoped_pending = Some(pending);
    }

    pub(super) fn commit_table_time_display(&mut self, ack: Ack, committed: bool) {
        if !self
            .time_display_read
            .scoped_pending
            .as_ref()
            .and_then(|pending| pending.staged.as_ref())
            .is_some_and(|stage| stage.ack == ack)
        {
            return;
        }
        let pending = self
            .time_display_read
            .scoped_pending
            .take()
            .expect("matched scoped commit");
        let candidate = pending.candidate;
        if !committed || !self.pending_time_display_is_current(&candidate) {
            return self.reject_time_display(&candidate);
        }
        let Some(owner) = self.table_page_size_owner(&candidate.owner.table) else {
            return self.reject_time_display(&candidate);
        };
        let StagedPage { page, paint, .. } = pending.staged.expect("matched private stage");
        let generation = ack.owner.read_generation;
        self.start_table_read_generation(generation);
        self.table_page_size_read = Some((owner.clone(), generation, candidate.owner.page_size));
        self.time_display_read.consumed_generation = Some(generation);
        self.deliver_table_page(generation, Ok(page));
        self.grid.time_display_accepted = Some(paint);
        self.time_display_read.raw_seed = Some(RawSeed {
            request: RawRequest {
                owner,
                attachment: candidate.owner.context.attachment,
                read: generation,
                page_size: candidate.owner.page_size,
            },
            primary_key: candidate.primary_key,
        });
    }
}
