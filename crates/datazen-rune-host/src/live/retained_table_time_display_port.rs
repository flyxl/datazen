//! Dedicated Native FIFO exchange. Publishing is not a consequence of a
//! successful SQL read or of polling: the mounted UI must accept one offer.
use super::{run, source, AcceptedRawPage, OpenedProfile, ReadScope, Refusal, StagedRead};
use crate::live::{
    self, table_page_receipt, LiveSession, NativeTableDefaultOrder, QueuedSqlAdmission,
    RowChangeTableContext,
};
use crate::settings::time_display::authority::{
    AuthorityFailure, TimeDisplayAuthority, TimeDisplayLease,
};
use crate::FileConnectionRepository;
use datazen_driver_api::{CountStrategy, TableSchema};
use datazen_driver_bundle::file as local_db;
use datazen_ui_api::{
    native_table_time_display as dto, NativeAppliedTablePlan, NativeTablePage,
    NativeTablePlanCount, NativeTableRowCount, TablePage,
};
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};

pub(in crate::live) const UNAVAILABLE: &str = "Time Display is not available for this table.";
type Policy = (NativeTableDefaultOrder, Option<CountStrategy>);
type Attachment = datazen_ui_api::native_sql_close::Owner;

pub(in crate::live) struct Port {
    authority: Mutex<Option<Arc<TimeDisplayAuthority>>>,
    route: Mutex<Route>,
    proven_attachment: Arc<Mutex<Option<Attachment>>>,
}

#[derive(Default)]
struct Route {
    last_reserved: u32,
    request: Option<dto::Candidate>,
    offered: Option<dto::Ack>,
    ack_queued: bool,
}

impl Route {
    fn retire(&mut self) {
        self.request = None;
        self.offered = None;
        self.ack_queued = false;
    }
}

impl Port {
    pub(in crate::live) fn new(proven_attachment: Arc<Mutex<Option<Attachment>>>) -> Self {
        Self {
            authority: Mutex::new(None),
            route: Mutex::new(Route::default()),
            proven_attachment,
        }
    }

    pub(in crate::live) fn attach(&self, authority: TimeDisplayAuthority) -> bool {
        let Ok(mut slot) = self.authority.lock() else {
            return false;
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(Arc::new(authority));
        true
    }

    pub(in crate::live) fn authority(&self) -> Option<Arc<TimeDisplayAuthority>> {
        self.authority.try_lock().ok()?.clone()
    }

    pub(in crate::live) fn observe(&self) {
        if let Some(authority) = self.authority() {
            let _ = authority.refresh();
        }
    }

    pub(in crate::live) fn context(&self, session: &Mutex<LiveSession>) -> Option<dto::Context> {
        let lease = self.authority()?.try_current()?;
        let live = session.try_lock().ok()?;
        if !live.read_only
            || live.database.as_deref() != Some(local_db::CATALOG)
            || live.opened_file_identity.is_none()
        {
            return None;
        }
        let close = live::file_close_owner(&live)?;
        if self.proven_attachment.try_lock().ok()?.as_ref() != Some(&close) {
            return None;
        }
        let attachment = live::navigator_objects::attachment(&live)?;
        (local_db::supports(&attachment.engine)).then_some(dto::Context {
            attachment,
            preference_epoch: dto::PreferenceEpoch::new(lease.epoch()),
        })
    }

    pub(in crate::live) fn begin(
        &self,
        live: &Mutex<LiveSession>,
        request: dto::Candidate,
        send: impl FnOnce(dto::Candidate) -> bool,
    ) -> bool {
        if self.context(live).as_ref() != Some(&request.owner.context)
            || request.owner.read_generation <= request.prior_read_generation
            || request.owner.page != 0
            || ![25, 50, 100, 200, 500].contains(&request.owner.page_size)
            || request.owner.catalog_database != local_db::CATALOG
            || request.owner.catalog_schema != local_db::CATALOG
            || request.owner.physical_database != local_db::CATALOG
            || request.owner.physical_namespace.is_some()
            || !known_name(&request.owner.table)
            || !known_name(&request.primary_key)
        {
            return false;
        }

        let Ok(mut route) = self.route.try_lock() else {
            return false;
        };
        if route.request.is_some() || request.owner.read_generation <= route.last_reserved {
            return false;
        }
        if !send(request.clone()) {
            return false;
        }
        route.last_reserved = request.owner.read_generation;
        route.request = Some(request);
        true
    }

    pub(in crate::live) fn retire_through(&self, generation: u32) {
        if let Ok(mut route) = self.route.lock() {
            if route
                .request
                .as_ref()
                .is_some_and(|r| r.owner.read_generation <= generation)
            {
                route.retire();
            }
        }
    }

    pub(in crate::live) fn retire(&self, request: &dto::Candidate) {
        if let Ok(mut route) = self.route.lock() {
            if route.request.as_ref() == Some(request) {
                route.retire();
            }
        }
    }

    pub(in crate::live) fn finish(&self, ack: &dto::Ack) {
        if let Ok(mut route) = self.route.lock() {
            if route.ack_queued && route.offered.as_ref() == Some(ack) {
                route.retire();
            }
        }
    }

    fn still_requested(&self, request: &dto::Candidate) -> bool {
        self.route
            .lock()
            .is_ok_and(|route| route.request.as_ref() == Some(request))
    }

    pub(in crate::live) fn offer(
        &self,
        live: &Mutex<LiveSession>,
        request: &dto::Candidate,
        result: Result<Offer, Refusal>,
    ) -> (Result<NativeTablePage, String>, Option<dto::Delivery>) {
        let current = self.context(live).as_ref() == Some(&request.owner.context);
        let Ok(mut route) = self.route.lock() else {
            return (Err(UNAVAILABLE.into()), None);
        };
        if route.request.as_ref() != Some(request) || !current {
            if route.request.as_ref() == Some(request) {
                route.retire();
            }
            return (Err(UNAVAILABLE.into()), None);
        }
        match result {
            Ok(offer) if offer.proof.owner == request.owner && route.offered.is_none() => {
                route.offered = Some(dto::Ack {
                    owner: offer.proof.owner.clone(),
                    ticket: offer.proof.ticket,
                });
                (Ok(offer.page), Some(offer.proof))
            }
            Ok(_) => (Err(UNAVAILABLE.into()), None),
            Err(error) => {
                route.retire();
                (Err(error_message(error).into()), None)
            }
        }
    }

    pub(in crate::live) fn accept(
        &self,
        live: &Mutex<LiveSession>,
        ack: dto::Ack,
        send: impl FnOnce(dto::Ack) -> bool,
    ) -> bool {
        if self.context(live).as_ref() != Some(&ack.owner.context) {
            return false;
        }
        let Ok(mut route) = self.route.try_lock() else {
            return false;
        };
        if route.ack_queued
            || route.offered.as_ref() != Some(&ack)
            || route.request.as_ref().map(|r| &r.owner) != Some(&ack.owner)
        {
            return false;
        }
        if !send(ack) {
            route.retire();
            return false;
        }
        route.ack_queued = true;
        true
    }
}

pub(in crate::live) struct Offer {
    page: NativeTablePage,
    proof: dto::Delivery,
}

#[derive(Default)]
pub(in crate::live) struct Worker {
    stock_seed: Option<AcceptedRawPage>,
    committed: Option<RawOverlay>,
    predecessor: Option<RawOverlay>,
    staged: Option<Pending>,
    next_ticket: u64,
}

struct RawOverlay {
    seed: AcceptedRawPage,
    receipt: table_page_receipt::Receipt,
}

struct Pending {
    request: dto::Candidate,
    ticket: dto::Ticket,
    stage: StagedRead,
    lease: TimeDisplayLease,
}

fn policy(document: &Mutex<serde_json::Value>) -> Option<Policy> {
    let doc = document.lock().ok()?;
    Some((
        live::native_table_default_order(&doc),
        live::native_requested_row_count(live::effective_native_row_count_mode(&doc)),
    ))
}

impl Worker {
    pub(in crate::live) fn clear(&mut self) {
        self.stock_seed = None;
        self.committed = None;
        self.predecessor = None;
        self.staged = None;
    }

    pub(in crate::live) fn prune(&mut self, port: &Port, live: &Mutex<LiveSession>) {
        if self
            .staged
            .as_ref()
            .is_some_and(|pending| !port.still_requested(&pending.request))
        {
            self.staged = None;
        }
        if self.stock_seed.as_ref().is_some_and(|prior| {
            live.try_lock().ok().is_some_and(|live| {
                live::file_close_owner(&live).as_ref() != Some(&prior.attachment)
            })
        }) {
            self.clear();
        }
    }

    pub(in crate::live) fn receipt(
        &self,
        owner: &datazen_ui_api::native_grid_export::Page,
    ) -> Option<&table_page_receipt::Receipt> {
        [self.committed.as_ref(), self.predecessor.as_ref()]
            .into_iter()
            .flatten()
            .map(|overlay| &overlay.receipt)
            .find(|receipt| &receipt.owner == owner)
    }

    fn seed(&self, generation: u32) -> Option<&AcceptedRawPage> {
        [
            self.stock_seed.as_ref(),
            self.committed.as_ref().map(|o| &o.seed),
            self.predecessor.as_ref().map(|o| &o.seed),
        ]
        .into_iter()
        .flatten()
        .find(|seed| seed.generation == generation)
    }

    pub(in crate::live) fn note_stock(
        &mut self,
        opened: Option<&OpenedProfile>,
        schema: Option<TableSchema>,
        page: Option<&NativeTablePage>,
        generation: u32,
        settings: Policy,
    ) {
        self.clear();
        let (Some((attachment, profile)), Some(schema), Some(page)) = (opened, schema, page) else {
            return;
        };
        let [pk] = schema.primary_keys.as_slice() else {
            return;
        };
        if page.page.page != 0
            || page.page.table != schema.table_name
            || page.page.read_only.is_none()
            || page.page.rows.len() > page.page.page_size as usize
            || !page.bounded_offset
            || page.page.primary_key.as_slice() != [pk.clone()]
            || !page
                .page
                .columns
                .iter()
                .map(String::as_str)
                .eq(schema.columns.iter().map(|c| c.name.as_str()))
            || !matches!(page.row_count, NativeTableRowCount::Exact(_))
            || settings.0 != NativeTableDefaultOrder::Driver
        {
            return;
        }
        self.stock_seed = Some(AcceptedRawPage {
            attachment: attachment.clone(),
            profile: Arc::clone(profile),
            // The real tab is learned from the subsequent exact AppState
            // action carrying this displayed generation and owner.
            tab: None,
            generation,
            schema,
            page_size: page.page.page_size,
            default_order: settings.0,
            count_strategy: settings.1,
        });
    }

    pub(in crate::live) async fn read(
        &mut self,
        port: &Port,
        live: &Mutex<LiveSession>,
        repo: Option<&FileConnectionRepository>,
        opened: Option<&OpenedProfile>,
        request: &dto::Candidate,
        document: &Mutex<serde_json::Value>,
    ) -> Result<Offer, Refusal> {
        self.staged = None;
        if !port.still_requested(request) {
            return Err(Refusal::Stale);
        }
        // An offer does not move the last published raw receipt. A canceled
        // or refused offer must leave that exact stock seed retryable.
        let mut prior = self
            .seed(request.prior_read_generation)
            .cloned()
            .ok_or(Refusal::Unsupported)?;
        let owner = &request.owner;
        if prior.generation != request.prior_read_generation
            || prior.page_size != owner.page_size
            || prior.tab.is_some_and(|tab| tab != owner.ui_tab)
            || prior.schema.table_name != owner.table
            || prior.schema.primary_keys.as_slice() != [request.primary_key.clone()]
            || prior.attachment.connection_id != owner.context.attachment.connection
            || prior.attachment.session_generation != owner.context.attachment.generation
        {
            return Err(Refusal::Stale);
        }
        prior.tab = Some(owner.ui_tab);
        let authority = port.authority().ok_or(Refusal::Stale)?;
        let lease = authority
            .refresh()
            .ok()
            .flatten()
            .filter(|lease| {
                dto::PreferenceEpoch::new(lease.epoch()) == owner.context.preference_epoch
            })
            .ok_or(Refusal::Stale)?;
        let (current_default_order, current_count_strategy) =
            policy(document).ok_or(Refusal::Stale)?;
        let repo = repo.ok_or(Refusal::Stale)?;
        let stage = run(
            live,
            repo,
            opened,
            ReadScope {
                prior,
                next_generation: owner.read_generation,
                current_default_order,
                current_count_strategy,
            },
        )
        .await?;
        // Closed/rolled back by run() before any checks that might interact
        // with AppState or protected settings. No SQL retry on any refusal.
        if !port.still_requested(request)
            || authority.refresh().ok().flatten().is_none()
            || port.context(live).as_ref() != Some(&owner.context)
            || !authority.try_owns(&lease)
        {
            return Err(Refusal::Stale);
        }
        let next = self
            .next_ticket
            .checked_add(1)
            .and_then(NonZeroU64::new)
            .ok_or(Refusal::Unsupported)?;
        self.next_ticket = next.get();
        let ticket = dto::Ticket::new(next);
        let page = visible_page(&stage)?;
        let mut cells = Vec::with_capacity(stage.evidence.len());
        for cell in &stage.evidence {
            cells.push(dto::CellEvidence {
                row: u32::try_from(cell.row).map_err(|_| Refusal::InvalidResult)?,
                ordinal: u32::try_from(cell.ordinal).map_err(|_| Refusal::InvalidResult)?,
                raw_name: cell.raw_name.clone(),
                raw_text: cell.raw_text.clone(),
                declaration: match cell.declaration {
                    super::Declaration::DateTime => dto::TemporalDeclaration::DateTime,
                    super::Declaration::Timestamp => dto::TemporalDeclaration::Timestamp,
                },
            });
        }
        self.staged = Some(Pending {
            request: request.clone(),
            ticket,
            stage,
            lease,
        });
        Ok(Offer {
            page,
            proof: dto::Delivery {
                owner: owner.clone(),
                ticket,
                cells,
            },
        })
    }

    pub(in crate::live) fn promote(
        &mut self,
        port: &Port,
        live: &Mutex<LiveSession>,
        repo: Option<&FileConnectionRepository>,
        opened: Option<&OpenedProfile>,
        ack: &dto::Ack,
        document: &Mutex<serde_json::Value>,
    ) -> bool {
        let committed = self.promote_exact(port, live, repo, opened, ack, document);
        port.finish(ack);
        committed
    }

    fn promote_exact(
        &mut self,
        port: &Port,
        live: &Mutex<LiveSession>,
        repo: Option<&FileConnectionRepository>,
        opened: Option<&OpenedProfile>,
        ack: &dto::Ack,
        document: &Mutex<serde_json::Value>,
    ) -> bool {
        // A mismatched/replayed ticket never discards a different stage.
        if self.staged.as_ref().is_none_or(|pending| {
            pending.ticket != ack.ticket || pending.request.owner != ack.owner
        }) {
            return false;
        }
        let Some(Pending {
            request,
            stage,
            lease,
            ..
        }) = self.staged.take()
        else {
            return false;
        };
        let (Some(authority), Some(repo)) = (port.authority(), repo) else {
            return false;
        };
        if !port.still_requested(&request)
            || self.seed(request.prior_read_generation).is_none()
            || policy(document)
                != Some((
                    stage.scope.current_default_order,
                    stage.scope.current_count_strategy,
                ))
            || source(live, repo, opened, &stage.scope.prior).is_err()
            || authority.refresh().ok().flatten().is_none()
            || port.context(live).as_ref() != Some(&ack.owner.context)
        {
            return false;
        }

        // Build from typed cells, never from painted UI values. The schema
        // was required to match the predecessor exactly; don't overwrite the
        // existing schema cache or the ordinary grid export receipt.
        let admission = QueuedSqlAdmission::capture(live);
        let mut seed = stage.scope.prior;
        let schema = stage.result.schema;
        let table = schema.table_name.clone();
        let context = RowChangeTableContext {
            connection_id: ack.owner.context.attachment.connection.clone(),
            db_session_id: "datazen-native".into(),
            driver_type: local_db::ENGINE.into(),
            database: Some(local_db::CATALOG.into()),
            schema: None,
            table: table.clone(),
        };
        let receipt = table_page_receipt::Receipt {
            owner: datazen_ui_api::native_grid_export::Page {
                connection: context.connection_id.clone(),
                session: ack.owner.context.attachment.generation,
                generation: ack.owner.read_generation,
                table,
                bound: None,
            },
            admission,
            context,
            filters: None,
            sorts: None,
            order: seed.default_order,
            headers: schema
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect(),
            declarations: schema.columns.iter().map(|column| column.data_type.clone()).collect(),
            primary_keys: schema.primary_keys.clone(),
            schema_matches_page: false,
            page: stage.result.page.page,
            page_size: stage.result.page.page_size,
            // The staged feature has its own receipt validation; this
            // change only certifies the standard inline table export.
            provenance: datazen::table_browsing::api::NativeRowProvenance::Unconfirmed,
            rows: stage.result.page.rows,
        };
        seed.generation = ack.owner.read_generation;
        seed.schema = schema;
        let Ok(route) = port.route.lock() else {
            return false;
        };
        if !route.ack_queued
            || route.request.as_ref() != Some(&request)
            || route.offered.as_ref() != Some(ack)
        {
            return false;
        }
        let replaced = authority.with_owned(&lease, || {
            // The confirmation may arrive after the UI has left this route.
            // Keep its last positively observed raw predecessor selectable
            // by exact export owner until an ordinary read replaces the lane.
            let mut retired = (self.committed.take(), self.predecessor.take());
            let prior = request.prior_read_generation;
            self.predecessor = if retired
                .0
                .as_ref()
                .is_some_and(|o| o.seed.generation == prior)
            {
                retired.0.take()
            } else if retired
                .1
                .as_ref()
                .is_some_and(|o| o.seed.generation == prior)
            {
                retired.1.take()
            } else {
                None
            };
            self.committed = Some(RawOverlay { seed, receipt });
            retired
        });
        // Raw buffers may be large. Release both fences before dropping them.
        drop(route);
        replaced.is_some()
    }
}

fn known_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.contains('\0')
}

pub(in crate::live) fn settings_error(error: AuthorityFailure) -> dto::SettingsWriteError {
    match error {
        AuthorityFailure::Busy => dto::SettingsWriteError::Busy,
        AuthorityFailure::Refused => dto::SettingsWriteError::Refused,
        AuthorityFailure::Stale => dto::SettingsWriteError::Stale,
        AuthorityFailure::Persistence => dto::SettingsWriteError::Persistence,
    }
}

fn error_message(error: Refusal) -> &'static str {
    match error {
        Refusal::Stale => {
            "The table or Time Display preference changed. The previous rows were kept."
        }
        Refusal::Unsupported => {
            "Time Display does not support this table or page. Use normal Refresh to reload raw rows."
        }
        Refusal::ReadFailed => {
            "The retained Time Display read was refused. The previous rows were kept."
        }
        Refusal::InvalidResult => {
            "The result could not be verified for Time Display. The previous rows were kept."
        }
        Refusal::RollbackUnconfirmed => {
            "The retained read could not be closed safely. The previous rows were kept."
        }
    }
}

fn visible_page(stage: &StagedRead) -> Result<NativeTablePage, Refusal> {
    let read = &stage.result.page;
    let preview = &stage.result.preview;
    let row_count = NativeTableRowCount::from_reported(read.total_rows, read.total_rows_kind);
    let NativeTableRowCount::Exact(total) = row_count else {
        return Err(Refusal::Unsupported);
    };
    if preview.count_kind != CountStrategy::Exact {
        return Err(Refusal::InvalidResult);
    }
    let (columns, column_types) = read
        .columns
        .iter()
        .map(|column| (column.name.clone(), column.data_type.clone()))
        .unzip();
    Ok(NativeTablePage {
        applied_plan: Some(NativeAppliedTablePlan {
            data_sql: preview.data_sql.clone(),
            count_sql: preview.count_sql.clone(),
            exact_count_sql: preview.exact_count_sql.clone(),
            count_kind: NativeTablePlanCount::Exact,
        }),
        cell_copy_kinds: live::native_cell_presentation(&read.rows, true),
        column_types,
        page: TablePage {
            table: stage.result.schema.table_name.clone(),
            columns,
            rows: read
                .rows
                .iter()
                .map(|row| row.iter().map(|cell| live::cell_text(cell.as_ref())).collect())
                .collect(),
            page: read.page,
            page_size: read.page_size,
            total_rows: u32::try_from(total).unwrap_or(u32::MAX),
            sort: None,
            filter: None,
            primary_key: stage.result.schema.primary_keys.clone(),
            read_only: Some("Connection is read only.".to_owned()),
        },
        row_count,
        primitive_identity_proven: false,
        bounded_offset: true, // Core candidate already qualified the bounded first page.
    })
}
