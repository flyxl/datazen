//! Opt-in exact selected report. Never use the unbound legacy aggregate worker.
use super::{LiveAdapter, LiveSession, QueuedSqlAdmission, QueuedSqlOwner};
use crate::{backend::HostProfiles, dashboards::legacy_report_candidate as report, startup_diagnostics_consent::ProfileAnchor};
use datazen_driver_api::{retained_report::RetainedReportSource, ConnectionHandle};
use datazen_ui_api::native_legacy_dashboard_report as ui;
use std::{path::Path,sync::{Arc,Mutex}};

use crate::{FileConnectionRepository, store::saved_delete::SavedDeleteTicket};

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
    pub(super) result: Result<Vec<ui::ReportRow>,ui::RunError>,
}

fn current_sql(session:&LiveSession)->Option<(QueuedSqlOwner,String,Arc<dyn RetainedReportSource>,ConnectionHandle)>{
    session.opened_report_profile.as_ref()?;
    if !session.read_only {return None;}
    Some((QueuedSqlAdmission::snapshot(session)?,session.database.clone()?,
        Arc::clone(session.retained_report_source.as_ref()?),session.handle.as_ref()?.clone()))
}

pub(super) fn supported(adapter:&LiveAdapter)->bool { adapter.startup_diagnostics.is_some() }

pub(super) fn offer(adapter:&LiveAdapter,request:&ui::RunRequest)->bool{
    supported(adapter) && request.board_id==crate::dashboards::DEFAULT_DASHBOARD_ID
        && uuid::Uuid::parse_str(&request.widget_id).is_ok() && !request.workflow_id.is_empty()
        && adapter.session.lock().ok().and_then(|s|current_sql(&s)).is_some()
        && adapter.dashboard_store.legacy_report_cached_shape(request)
}

pub(super) fn prepare(adapter:&LiveAdapter,request:ui::RunRequest)->Option<Job>{
    if !offer(adapter,&request){return None;}
    let anchor=adapter.startup_diagnostics.as_ref()?.profile.try_clone_current()?;
    let repository=Arc::clone(adapter.rename_repository.as_ref()?);
    let (owner,namespace,source,opened_profile)= {
        let session=adapter.session.lock().ok()?;
        let (owner,namespace,source,_)=current_sql(&session)?;
        (owner,namespace,source,Arc::clone(session.opened_report_profile.as_ref()?))
    };
    if !source_current(&repository,&opened_profile){return None;}
    let profile_revision=adapter.profiles.revision_of(&owner.connection);
    let current=|| matches(&anchor,&owner,&namespace,&source,profile_revision,&adapter.session,&adapter.profiles).is_some();
    let admission=report::prepare_selected(&anchor,&adapter.data_dir,request.clone(),&owner.connection,&namespace,current).ok()?;
    Some(Job{request,anchor,owner,namespace,source,profile_revision,repository,opened_profile,admission})
}

// Check the original opened revision; do not synthesize a new open grant
// from whichever row currently has the configured id. This is not called
// during idle views. Worker and terminal checks repeat it across queue waits.
fn source_current(repo:&FileConnectionRepository, opened:&SavedDeleteTicket)->bool {
    repo.report_open_ticket_current(&crate::host_connection_scope(),opened).unwrap_or(false)
}

fn matches(anchor:&ProfileAnchor,owner:&QueuedSqlOwner,namespace:&str,source:&Arc<dyn RetainedReportSource>,revision:u64,session:&Mutex<LiveSession>,
    profiles:&HostProfiles)->Option<ConnectionHandle>{
    if !anchor.is_current()||profiles.revision_of(&owner.connection)!=revision {return None;}
    let (now,now_namespace,now_source,handle)= { let session=session.lock().ok()?; current_sql(&session)? };
    (now==*owner && now_namespace==namespace && Arc::ptr_eq(&now_source,source)).then_some(handle)
}

pub(super) async fn run(mut job:Job,data:&Path,session:&Mutex<LiveSession>,profiles:&HostProfiles)->Answer{
    let Job {anchor,owner,namespace,source,profile_revision,repository,opened_profile,admission,..}=&mut job;
    let current=|| source_current(repository,opened_profile).then(|| matches(anchor,owner,namespace,source,*profile_revision,session,profiles)).flatten();
    let result=match current(){
        Some(handle)=>report::run_selected(anchor,data,admission,source.as_ref(),&handle,||current().is_some()).await,
        None=>Err(ui::RunError::IdentityChanged),
    };
    Answer{job,result}
}

impl Answer {
    pub(super) fn finish(self,adapter:&LiveAdapter)->(ui::RunRequest,Result<Vec<ui::ReportRow>,ui::RunError>){
        let Self{job,result}=self;
        let authority=||supported(adapter)&&source_current(&job.repository,&job.opened_profile)&&matches(&job.anchor,&job.owner,&job.namespace,&job.source,job.profile_revision,
            &adapter.session,&adapter.profiles).is_some();
        let result=if authority() && (result.is_err()||job.admission.receipt_is_current(&job.anchor,&adapter.data_dir))
            && authority(){result}else{Err(ui::RunError::IdentityChanged)};
        (job.request,result)
    }
}
