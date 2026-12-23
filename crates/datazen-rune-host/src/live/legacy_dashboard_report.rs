//! Opt-in exact selected report. Never use the unbound legacy aggregate worker.
use super::{LiveAdapter, LiveSession, QueuedSqlAdmission, QueuedSqlOwner};
use crate::{
    backend::HostProfiles, dashboards::legacy_report_candidate as report,
    startup_diagnostics_consent::ProfileAnchor,
};
use datazen_driver_api::{retained_report::RetainedReportSource, ConnectionHandle};
use datazen_ui_api::native_legacy_dashboard_report as ui;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use crate::{store::saved_delete::SavedDeleteTicket, FileConnectionRepository};

pub(super) struct Job {
    pub(super) request: ui::RunRequest,
    anchor: ProfileAnchor,
    owner: QueuedSqlOwner,
    namespace: String,
    source: Arc<dyn RetainedReportSource>,
    profile_revision: u64,
    repository: Arc<FileConnectionRepository>,
    opened_profile: Arc<SavedDeleteTicket>,
    admission: report::PreparedLegacyReport,
}
pub(super) struct Answer {
    pub(super) job: Job,
    pub(super) result: Result<Vec<ui::ReportRow>, ui::RunError>,
}

pub(super) fn current_sql(
    session: &LiveSession,
) -> Option<(
    QueuedSqlOwner,
    String,
    Arc<dyn RetainedReportSource>,
    ConnectionHandle,
)> {
    session.opened_report_profile.as_ref()?;
    if !session.read_only {
        return None;
    }
    Some((
        QueuedSqlAdmission::snapshot(session)?,
        session.database.clone()?,
        Arc::clone(session.retained_report_source.as_ref()?),
        session.handle.as_ref()?.clone(),
    ))
}

pub(super) fn supported(adapter: &LiveAdapter) -> bool {
    adapter.startup_diagnostics.is_some()
}

pub(super) fn offer(adapter: &LiveAdapter, request: &ui::RunRequest) -> bool {
    supported(adapter)
        && request.board_id == crate::dashboards::DEFAULT_DASHBOARD_ID
        && uuid::Uuid::parse_str(&request.widget_id).is_ok()
        && !request.workflow_id.is_empty()
        && adapter
            .session
            .lock()
            .ok()
            .and_then(|s| current_sql(&s))
            .is_some()
        && adapter.dashboard_store.legacy_report_cached_shape(request)
}

pub(super) fn prepare(adapter: &LiveAdapter, request: ui::RunRequest) -> Option<Job> {
    if !offer(adapter, &request) {
        return None;
    }
    let anchor = adapter
        .startup_diagnostics
        .as_ref()?
        .profile
        .try_clone_current()?;
    let repository = Arc::clone(adapter.rename_repository.as_ref()?);
    let (owner, namespace, source, opened_profile) = {
        let session = adapter.session.lock().ok()?;
        let (owner, namespace, source, _) = current_sql(&session)?;
        (
            owner,
            namespace,
            source,
            Arc::clone(session.opened_report_profile.as_ref()?),
        )
    };
    if !source_current(&repository, &opened_profile) {
        return None;
    }
    let profile_revision = adapter.profiles.revision_of(&owner.connection);
    let current = || {
        matches(
            &anchor,
            &owner,
            &namespace,
            &source,
            profile_revision,
            &adapter.session,
            &adapter.profiles,
        )
        .is_some()
    };
    let admission = report::prepare_selected(
        &anchor,
        &adapter.data_dir,
        request.clone(),
        &owner.connection,
        &namespace,
        current,
    )
    .ok()?;
    Some(Job {
        request,
        anchor,
        owner,
        namespace,
        source,
        profile_revision,
        repository,
        opened_profile,
        admission,
    })
}

// Check the original opened revision; do not synthesize a new open grant
// from whichever row currently has the configured id. This is not called
// during idle views. Worker and terminal checks repeat it across queue waits.
pub(super) fn source_current(repo: &FileConnectionRepository, opened: &SavedDeleteTicket) -> bool {
    repo.report_open_ticket_current(&crate::host_connection_scope(), opened)
        .unwrap_or(false)
}

fn matches(
    anchor: &ProfileAnchor,
    owner: &QueuedSqlOwner,
    namespace: &str,
    source: &Arc<dyn RetainedReportSource>,
    revision: u64,
    session: &Mutex<LiveSession>,
    profiles: &HostProfiles,
) -> Option<ConnectionHandle> {
    if !anchor.is_current() || profiles.revision_of(&owner.connection) != revision {
        return None;
    }
    let (now, now_namespace, now_source, handle) = {
        let session = session.lock().ok()?;
        current_sql(&session)?
    };
    (now == *owner && now_namespace == namespace && Arc::ptr_eq(&now_source, source))
        .then_some(handle)
}

pub(super) async fn run(
    mut job: Job,
    data: &Path,
    session: &Mutex<LiveSession>,
    profiles: &HostProfiles,
) -> Answer {
    let Job {
        anchor,
        owner,
        namespace,
        source,
        profile_revision,
        repository,
        opened_profile,
        admission,
        ..
    } = &mut job;
    let current = || {
        source_current(repository, opened_profile)
            .then(|| {
                matches(
                    anchor,
                    owner,
                    namespace,
                    source,
                    *profile_revision,
                    session,
                    profiles,
                )
            })
            .flatten()
    };
    let result = match current() {
        Some(handle) => {
            report::run_selected(anchor, data, admission, source.as_ref(), &handle, || {
                current().is_some()
            })
            .await
        }
        None => Err(ui::RunError::IdentityChanged),
    };
    Answer { job, result }
}

impl Answer {
    pub(super) fn finish(
        self,
        adapter: &LiveAdapter,
    ) -> (ui::RunRequest, Result<Vec<ui::ReportRow>, ui::RunError>) {
        let Self { job, result } = self;
        let authority = || {
            supported(adapter)
                && source_current(&job.repository, &job.opened_profile)
                && matches(
                    &job.anchor,
                    &job.owner,
                    &job.namespace,
                    &job.source,
                    job.profile_revision,
                    &adapter.session,
                    &adapter.profiles,
                )
                .is_some()
        };
        let result = if authority()
            && (result.is_err()
                || job
                    .admission
                    .receipt_is_current(&job.anchor, &adapter.data_dir))
            && authority()
        {
            result
        } else {
            Err(ui::RunError::IdentityChanged)
        };
        (job.request, result)
    }
}

use crate::dashboards::legacy_report_title::LegacyTitleLease;
use datazen_ui_api::native_dashboard_widget_edit as title_ui;

/// Authority captured at opening. Save never borrows the active driver's query handle.
pub(super) struct TitleJob {
    anchor: ProfileAnchor,
    owner: QueuedSqlOwner,
    namespace: String,
    source: Arc<dyn RetainedReportSource>,
    revision: u64,
    repository: Arc<FileConnectionRepository>,
    opened: Arc<SavedDeleteTicket>,
    lease: LegacyTitleLease,
}

pub(super) fn prepare_title(
    adapter: &LiveAdapter,
    target: title_ui::Target,
    generation: u64,
) -> Result<(TitleJob, String), title_ui::Error> {
    use title_ui::Error;
    let request = ui::RunRequest {
        board_id: target.board_id,
        widget_id: target.widget_id,
        workflow_id: target.workflow_id,
        generation,
    };
    if !offer(adapter, &request) {
        return Err(Error::Refused);
    }
    let anchor = adapter
        .startup_diagnostics
        .as_ref()
        .and_then(|d| d.profile.try_clone_current())
        .ok_or(Error::Stale)?;
    let repository = adapter
        .rename_repository
        .as_ref()
        .cloned()
        .ok_or(Error::Unavailable)?;
    let (owner, namespace, source, opened) = {
        let session = adapter.session.lock().map_err(|_| Error::Unavailable)?;
        let (owner, namespace, source, _) = current_sql(&session).ok_or(Error::Stale)?;
        let opened = session
            .opened_report_profile
            .as_ref()
            .cloned()
            .ok_or(Error::Stale)?;
        (owner, namespace, source, opened)
    };
    let revision = adapter.profiles.revision_of(&owner.connection);
    if !source_current(&repository, &opened)
        || matches(
            &anchor,
            &owner,
            &namespace,
            &source,
            revision,
            &adapter.session,
            &adapter.profiles,
        )
        .is_none()
    {
        return Err(Error::Stale);
    }
    let (lease, title) = adapter.dashboard_store.prepare_legacy_title(
        &crate::dashboards::host_scope(),
        &anchor,
        &adapter.data_dir,
        request,
        &owner.connection,
        &namespace,
    )?;
    Ok((
        TitleJob {
            anchor,
            owner,
            namespace,
            source,
            revision,
            repository,
            opened,
            lease,
        },
        title,
    ))
}

impl TitleJob {
    pub(super) fn commit(
        self,
        adapter: &LiveAdapter,
        title: &str,
    ) -> Result<title_ui::Outcome, title_ui::Error> {
        let Self {
            anchor,
            owner,
            namespace,
            source,
            revision,
            repository,
            opened,
            lease,
        } = self;
        adapter.dashboard_store.commit_legacy_title(
            &crate::dashboards::host_scope(),
            &anchor,
            &adapter.data_dir,
            lease,
            title,
            |request| {
                request.generation == adapter.legacy_title_generation
                    && supported(adapter)
                    && source_current(&repository, &opened)
                    && matches(
                        &anchor,
                        &owner,
                        &namespace,
                        &source,
                        revision,
                        &adapter.session,
                        &adapter.profiles,
                    )
                    .is_some()
            },
        )
    }
}

use crate::dashboards::{observe_integer_table, IntegerTableObservation};
use datazen_driver_api::retained_report::{
    IntegerReportProjection, IntegerReportTable, RetainedTableReceipt,
};

/// A one-use job for a future explicit Table Run event. Not queued from
/// Save, mount, refresh, or History. The existing legacy job is unchanged.
#[allow(dead_code)]
pub(super) struct IntegerTableJob<S = Arc<dyn RetainedReportSource>> {
    request: ui::RunRequest,
    anchor: ProfileAnchor,
    owner: QueuedSqlOwner,
    namespace: String,
    source: S,
    revision: u64,
    repository: Arc<FileConnectionRepository>,
    opened: Arc<SavedDeleteTicket>,
    observed: IntegerTableObservation,
    plan: IntegerReportProjection,
}

#[allow(dead_code)]
pub(super) fn prepare_integer_table(
    adapter: &LiveAdapter,
    request: ui::RunRequest,
) -> Result<IntegerTableJob, ui::RunError> {
    use ui::RunError;
    let anchor = adapter
        .startup_diagnostics
        .as_ref()
        .and_then(|s| s.profile.try_clone_current())
        .ok_or(RunError::Unavailable)?;
    let repository = adapter
        .rename_repository
        .as_ref()
        .cloned()
        .ok_or(RunError::Unavailable)?;
    let (owner, namespace, source, opened) = {
        let session = adapter.session.lock().map_err(|_| RunError::Unavailable)?;
        let (owner, namespace, source, _) = current_sql(&session).ok_or(RunError::Unavailable)?;
        let opened = session
            .opened_report_profile
            .as_ref()
            .cloned()
            .ok_or(RunError::Unavailable)?;
        (owner, namespace, source, opened)
    };
    let revision = adapter.profiles.revision_of(&owner.connection);
    if !source_current(&repository, &opened) {
        return Err(RunError::IdentityChanged);
    }
    let (observed, plan) = observe_integer_table(
        &anchor,
        &adapter.data_dir,
        &request,
        &owner.connection,
        &namespace,
    )
    .map_err(|_| RunError::Unavailable)?;
    let job = IntegerTableJob {
        request,
        anchor,
        owner,
        namespace,
        source,
        revision,
        repository,
        opened,
        observed,
        plan,
    };
    job.revalidate(&adapter.data_dir, &adapter.session, &adapter.profiles)?;
    Ok(job)
}

#[allow(dead_code)]
impl<S> IntegerTableJob<S> {
    fn definition_current(&self, data: &Path) -> Result<(), ui::RunError> {
        use ui::RunError::IdentityChanged;
        if !source_current(&self.repository, &self.opened) {
            return Err(IdentityChanged);
        }
        if !observe_integer_table(
            &self.anchor,
            data,
            &self.request,
            &self.owner.connection,
            &self.namespace,
        )
        .is_ok_and(|(observed, _)| observed == self.observed)
        {
            return Err(IdentityChanged);
        }
        if !source_current(&self.repository, &self.opened) {
            return Err(IdentityChanged);
        }
        Ok(())
    }
}

#[allow(dead_code)]
impl IntegerTableJob {
    fn revalidate(
        &self,
        data: &Path,
        session: &Mutex<LiveSession>,
        profiles: &HostProfiles,
    ) -> Result<ConnectionHandle, ui::RunError> {
        use ui::RunError::IdentityChanged;
        self.definition_current(data)?;
        matches(
            &self.anchor,
            &self.owner,
            &self.namespace,
            &self.source,
            self.revision,
            session,
            profiles,
        )
        .ok_or(IdentityChanged)
    }

    /// Reopen existing history under the same scope as the first Run.
    /// This opens only the retained proof; it never reads the SQL rows.
    pub(super) async fn history<T>(
        self,
        data: &Path,
        session: &Mutex<LiveSession>,
        profiles: &HostProfiles,
        read_checked: impl FnOnce(
            [u8; 32],
            [u8; 32],
            [u8; 32],
            [u8; 32],
            &std::fs::File,
            &IntegerReportProjection,
            &dyn Fn() -> bool,
        ) -> Result<T, ui::RunError>,
    ) -> Result<T, ui::RunError> {
        let handle = self.revalidate(data, session, profiles)?;
        let proof = self
            .source
            .open(&handle)
            .await
            .map_err(|_| ui::RunError::Unavailable)?;
        let scope = proof
            .current_history_identity()
            .ok_or(ui::RunError::Unavailable)?;
        let profile = self
            .anchor
            .workflow_projection_store_revision()
            .ok_or(ui::RunError::Unavailable)?;
        let root = self
            .anchor
            .try_clone_current_root()
            .ok_or(ui::RunError::Unavailable)?;
        let current = || {
            proof.current_history_identity() == Some(scope)
                && self.revalidate(data, session, profiles).is_ok()
                && self.anchor.workflow_projection_store_revision() == Some(profile)
                && proof.current_history_identity() == Some(scope)
        };
        if !current() {
            return Err(ui::RunError::IdentityChanged);
        }
        let output = read_checked(
            self.observed.widget_birth,
            self.observed.workflow_revision,
            profile,
            scope,
            &root,
            &self.plan,
            &current,
        )?;
        current()
            .then_some(output)
            .ok_or(ui::RunError::IdentityChanged)
    }

    pub(super) async fn read(
        self,
        data: &Path,
        session: &Mutex<LiveSession>,
        profiles: &HostProfiles,
    ) -> Result<IntegerTableRead, ui::RunError> {
        use ui::RunError;
        let handle = self.revalidate(data, session, profiles)?;
        let reader = self
            .source
            .open(&handle)
            .await
            .map_err(|_| RunError::Unavailable)?;
        self.revalidate(data, session, profiles)?;
        let receipt = reader
            .read_integer_table(&handle, &self.plan)
            .await
            .map_err(|_| RunError::ReadFailed)?;
        self.revalidate(data, session, profiles)?;
        if !receipt.reader.still_current() {
            return Err(RunError::IdentityChanged);
        }
        Ok(IntegerTableRead { job: self, receipt })
    }
}

#[allow(dead_code)]
pub(super) struct IntegerTableRead {
    job: IntegerTableJob,
    receipt: RetainedTableReceipt,
}

#[allow(dead_code)]
impl IntegerTableRead {
    /// Give the existing scoped store genuine rows and a predicate it must
    /// check at publication. Never turn an absent proof into a history row.
    pub(super) fn publish<T>(
        self,
        adapter: &LiveAdapter,
        write_checked: impl FnOnce(
            [u8; 32],
            [u8; 32],
            [u8; 32],
            [u8; 32],
            &std::fs::File,
            &IntegerReportProjection,
            IntegerReportTable,
            &dyn Fn() -> bool,
        ) -> Result<T, ui::RunError>,
    ) -> Result<T, ui::RunError> {
        let Self {
            job,
            receipt: RetainedTableReceipt { reader, table },
        } = self;
        let scope = reader
            .current_history_identity()
            .ok_or(ui::RunError::Unavailable)?;
        let profile = job
            .anchor
            .workflow_projection_store_revision()
            .ok_or(ui::RunError::Unavailable)?;
        let root = job
            .anchor
            .try_clone_current_root()
            .ok_or(ui::RunError::Unavailable)?;
        let current = || {
            reader.current_history_identity() == Some(scope)
                && job
                    .revalidate(&adapter.data_dir, &adapter.session, &adapter.profiles)
                    .is_ok()
                && job.anchor.workflow_projection_store_revision() == Some(profile)
                && reader.current_history_identity() == Some(scope)
        };
        if !current() {
            return Err(ui::RunError::IdentityChanged);
        }
        let output = write_checked(
            job.observed.widget_birth,
            job.observed.workflow_revision,
            profile,
            scope,
            &root,
            &job.plan,
            table,
            &current,
        )?;
        current()
            .then_some(output)
            .ok_or(ui::RunError::IdentityChanged)
    }

    /// Current typed rows only. This is not a persisted run or history entry.
    pub(super) fn finish(self, adapter: &LiveAdapter) -> Result<IntegerReportTable, ui::RunError> {
        if !self.receipt.reader.still_current() {
            return Err(ui::RunError::IdentityChanged);
        }
        self.job
            .revalidate(&adapter.data_dir, &adapter.session, &adapter.profiles)?;
        if !self.receipt.reader.still_current() {
            return Err(ui::RunError::IdentityChanged);
        }
        Ok(self.receipt.table)
    }
}

#[cfg(feature = "native-workflow-widget-run")]
pub(super) mod stock {
    use super::*;
    use crate::dashboards::workflow_widget_history::{IntegerTableHistory, ScalarTableHistory};
    use datazen_driver_api::retained_report::{
        ReportScalar as DriverCell, RetainedReportDisplay, RetainedReportRead,
        RetainedScalarTableReceipt, ScalarReportProjection,
    };
    use datazen_ui_api::native_dashboard_integer_table::{
        Action, IntegerTable, Outcome, ReportScalar, RunSummary, ScalarTable, Target,
    };
    pub(in crate::live) struct Packet {
        pub target: Target,
        pub action: Action,
        pub job: IntegerTableJob,
        pub(in crate::live) predecessor: Option<DisplayGuard>,
    }
    pub(in crate::live) struct Answer {
        pub packet: Packet,
        proof: Option<(Box<dyn RetainedReportRead>, [u8; 32], [u8; 32])>,
        outcome: Outcome,
        detail_ids: Vec<(String, bool)>,
    }
    impl Answer {
        pub(in crate::live) fn unavailable(packet: Packet) -> Self {
            Self {
                packet,
                proof: None,
                outcome: Outcome::Unavailable,
                detail_ids: vec![],
            }
        }
        pub(in crate::live) fn finish(
            self,
            adapter: &LiveAdapter,
        ) -> (Target, Action, Outcome, Option<DisplayGuard>) {
            let Packet {
                target,
                action,
                job,
                predecessor,
            } = self.packet;
            let guard = self.proof.and_then(|(reader,source,profile)| {
                let observation = reader.into_display()?;
                let IntegerTableJob {request,anchor,owner,namespace,source: live_source,revision,
                    repository,opened,observed,plan} = job;
                let job = IntegerTableJob {request,anchor,owner,namespace,source:Arc::downgrade(&live_source),
                    revision,repository,opened,observed,plan};
                Some(DisplayGuard {
                target:target.clone(), detail_ids:match &action {
                    Action::Detail(_) => predecessor.as_ref().filter(|g| g.current(adapter) && g.source==source && g.profile==profile)
                        .map(|g|g.detail_ids.clone()).unwrap_or_default(),
                    _ => self.detail_ids,
                }, job, observation, source, profile, revoked:std::sync::atomic::AtomicBool::new(false),
                lease:datazen_ui_api::native_dashboard_integer_table::DisplayLease::from_host_nonce(*uuid::Uuid::new_v4().as_bytes()),
            })}).filter(|g|g.current(adapter) && (!matches!(action, Action::Detail(_)) || !g.detail_ids.is_empty()));
            let outcome = if guard.is_some() {
                self.outcome
            } else {
                Outcome::Unavailable
            };
            (target, action, outcome, guard)
        }
    }
    pub(in crate::live) struct DisplayGuard {
        pub(in crate::live) target: Target,
        pub(in crate::live) lease: datazen_ui_api::native_dashboard_integer_table::DisplayLease,
        detail_ids: Vec<(String, bool)>,
        job: IntegerTableJob<std::sync::Weak<dyn RetainedReportSource>>,
        observation: Box<dyn RetainedReportDisplay>,
        source: [u8; 32],
        profile: [u8; 32],
        revoked: std::sync::atomic::AtomicBool,
    }
    impl DisplayGuard {
        pub(in crate::live) fn saved_chart(&self) -> Option<datazen_ui_api::ChartConfig> {
            serde_json::from_str(self.job.observed.chart_json.as_deref()?).ok()
        }
        pub(in crate::live) fn admits_detail(
            &self,
            target: &Target,
            id: &str,
            job: &IntegerTableJob,
            adapter: &LiveAdapter,
        ) -> bool {
            self.target == *target
                && self.detail_ids.iter().any(|(previous, _)| previous == id)
                && self.job.observed == job.observed
                && self.job.owner == job.owner
                && self.job.source.ptr_eq(&Arc::downgrade(&job.source))
                && self.current(adapter)
        }
        pub(in crate::live) fn current(&self, adapter: &LiveAdapter) -> bool {
            use std::sync::atomic::Ordering::SeqCst;
            if self.revoked.load(SeqCst) {
                return false;
            }
            let ok = self.observation.current_history_identity() == Some(self.source)
                && self.job.definition_current(&adapter.data_dir).is_ok()
                && self.job.anchor.is_current()
                && adapter.profiles.revision_of(&self.job.owner.connection) == self.job.revision
                && adapter
                    .session
                    .lock()
                    .ok()
                    .and_then(|s| current_sql(&s))
                    .is_some_and(|(owner, namespace, source, _)| {
                        owner == self.job.owner
                            && namespace == self.job.namespace
                            && self.job.source.ptr_eq(&Arc::downgrade(&source))
                    })
                && self.job.anchor.workflow_projection_store_revision() == Some(self.profile)
                && self.observation.current_history_identity() == Some(self.source);
            if !ok {
                self.revoked.store(true, SeqCst);
            }
            ok && !self.revoked.load(SeqCst)
        }
    }

    pub(in crate::live) async fn run(
        packet: Packet,
        data: &Path,
        session: &Mutex<LiveSession>,
        profiles: &HostProfiles,
    ) -> Answer {
        let execute = async {
            let job = &packet.job;
            let handle = job.revalidate(data, session, profiles).ok()?;
            let proof = job.source.open(&handle).await.ok()?;
            let source = proof.current_history_identity()?;
            let profile = job.anchor.workflow_projection_store_revision()?;
            let root = job.anchor.try_clone_current_root()?;
            let current = |proof: &dyn RetainedReportRead| {
                proof.current_history_identity() == Some(source)
                    && job.revalidate(data, session, profiles).is_ok()
                    && job.anchor.workflow_projection_store_revision() == Some(profile)
                    && proof.current_history_identity() == Some(source)
            };
            if !current(proof.as_ref()) {
                return None;
            }
            let legacy = IntegerTableHistory::from_verified(
                job.observed.widget_birth,
                job.observed.workflow_revision,
                profile,
                source,
            );
            let plan = ScalarReportProjection {
                table: job.plan.table.clone(),
                primary_key: job.plan.primary_key.clone(),
                additional: job.plan.additional.clone(),
                limit: job.plan.limit,
            };
            let history = ScalarTableHistory::from_verified(
                job.observed.widget_birth,
                job.observed.workflow_revision,
                profile,
                source,
                &plan,
            )?;
            let (proof, outcome, detail_ids) = match &packet.action {
                Action::Run => {
                    let RetainedScalarTableReceipt { table, reader } =
                        proof.read_scalar_table(&handle, &plan).await.ok()?;
                    let id = uuid::Uuid::new_v4();
                    history.publish(&root, id, table, || current(reader.as_ref()))?;
                    (
                        reader,
                        Outcome::Published(id.to_string()),
                        vec![(id.to_string(), true)],
                    )
                }
                Action::History => {
                    let runs = history.list(&root, || current(proof.as_ref()))?;
                    let old = legacy.list(&root, &job.plan, || current(proof.as_ref()))?;
                    let mut indexed = Vec::new();
                    let mut seen = std::collections::HashSet::new();
                    for (r, scalar) in runs
                        .into_iter()
                        .map(|r| (r, true))
                        .chain(old.into_iter().map(|r| (r, false)))
                    {
                        if !seen.insert(r.execution) {
                            return None;
                        }
                        indexed.push((r, scalar));
                    }
                    indexed.sort_unstable_by_key(|(r, _)| {
                        std::cmp::Reverse((r.completed_at_ms, r.execution))
                    });
                    indexed.truncate(50);
                    let ids = indexed
                        .iter()
                        .map(|(r, s)| (r.execution.to_string(), *s))
                        .collect();
                    let runs = indexed
                        .into_iter()
                        .map(|(r, _)| RunSummary {
                            execution: r.execution.to_string(),
                            completed_at_ms: r.completed_at_ms,
                            row_count: r.row_count,
                        })
                        .collect();
                    (proof, Outcome::History(runs), ids)
                }
                Action::Detail(id) => {
                    let previous = packet.predecessor.as_ref()?;
                    let scalar = previous.detail_ids.iter().find(|(known, _)| known == id)?.1;
                    let execution = uuid::Uuid::parse_str(id).ok()?;
                    let outcome = if scalar {
                        let table = history.read(&root, execution, || current(proof.as_ref()))?;
                        let rows = table
                            .rows
                            .into_iter()
                            .map(|r| {
                                r.into_iter()
                                    .map(|c| match c {
                                        DriverCell::Null => ReportScalar::Null,
                                        DriverCell::Integer(n) => ReportScalar::Integer(n),
                                        DriverCell::Real(n) => ReportScalar::Real(n),
                                        DriverCell::Text(s) => ReportScalar::Text(s),
                                    })
                                    .collect()
                            })
                            .collect();
                        Outcome::ScalarDetail(ScalarTable {
                            columns: table.columns,
                            rows,
                        })
                    } else {
                        let table =
                            legacy.read(&root, execution, &job.plan, || current(proof.as_ref()))?;
                        Outcome::Detail(IntegerTable {
                            columns: table.columns,
                            rows: table.rows,
                        })
                    };
                    (proof, outcome, vec![])
                }
            };
            current(proof.as_ref()).then_some(((proof, source, profile), outcome, detail_ids))
        };
        match execute.await {
            Some((proof, outcome, detail_ids)) => Answer {
                packet,
                proof: Some(proof),
                outcome,
                detail_ids,
            },
            None => Answer::unavailable(packet),
        }
    }
}
