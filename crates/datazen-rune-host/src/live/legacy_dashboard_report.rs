//! Opt-in exact selected report. Never use the unbound legacy aggregate worker.
use super::{LiveAdapter, LiveSession, QueuedSqlAdmission, QueuedSqlOwner};
use crate::{backend::HostProfiles, dashboards::legacy_report_candidate as report, startup_diagnostics_consent::ProfileAnchor};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_legacy_dashboard_report as ui;
use std::{path::Path,sync::{Arc,Mutex}};

pub(super) struct Job {
    pub(super) request: ui::RunRequest,
    anchor: ProfileAnchor,
    owner: QueuedSqlOwner,
    main: String,
    profile_revision: u64,
    admission: report::PreparedLegacyReport,
}
pub(super) struct Answer {
    pub(super) job: Job,
    pub(super) result: Result<Vec<ui::ReportRow>,ui::RunError>,
}

fn current_sql(session:&LiveSession)->Option<(QueuedSqlOwner,String,Arc<dyn DatabaseDriver>,ConnectionHandle)>{
    let driver=session.driver.as_ref()?;
    if !session.read_only || session.database.as_deref()!=Some("main") || !driver.supports_retained_report(){return None;}
    Some((QueuedSqlAdmission::snapshot(session)?,session.sqlite_backup_identity.clone()?,
        Arc::clone(driver),session.handle.as_ref()?.clone()))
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
    let (owner,main,_,_)= { let session=adapter.session.lock().ok()?; current_sql(&session)? };
    let profile_revision=adapter.profiles.revision_of(&owner.connection);
    let current=|| matches(&anchor,&owner,&main,profile_revision,&adapter.session,&adapter.profiles).is_some();
    let admission=report::prepare_selected(&anchor,&adapter.data_dir,request.clone(),&owner.connection,"main",current).ok()?;
    Some(Job{request,anchor,owner,main,profile_revision,admission})
}

fn matches(anchor:&ProfileAnchor,owner:&QueuedSqlOwner,main:&str,revision:u64,session:&Mutex<LiveSession>,
    profiles:&HostProfiles)->Option<(Arc<dyn DatabaseDriver>,ConnectionHandle)>{
    if !anchor.is_current()||profiles.revision_of(&owner.connection)!=revision {return None;}
    let (now,now_main,driver,handle)= { let session=session.lock().ok()?; current_sql(&session)? };
    (now==*owner&&now_main==main).then_some((driver,handle))
}

pub(super) async fn run(mut job:Job,data:&Path,session:&Mutex<LiveSession>,profiles:&HostProfiles)->Answer{
    let Job {anchor,owner,main,profile_revision,admission,..}=&mut job;
    let current=||matches(anchor,owner,main,*profile_revision,session,profiles);
    let result=match current(){
        Some((driver,handle))=>report::run_selected(anchor,data,admission,main,driver.as_ref(),&handle,||current().is_some()).await,
        None=>Err(ui::RunError::IdentityChanged),
    };
    Answer{job,result}
}

impl Answer {
    pub(super) fn finish(self,adapter:&LiveAdapter)->(ui::RunRequest,Result<Vec<ui::ReportRow>,ui::RunError>){
        let Self{job,result}=self;
        let authority=||supported(adapter)&&matches(&job.anchor,&job.owner,&job.main,job.profile_revision,
            &adapter.session,&adapter.profiles).is_some();
        let result=if authority() && (result.is_err()||job.admission.receipt_is_current(&job.anchor,&adapter.data_dir))
            && authority(){result}else{Err(ui::RunError::IdentityChanged)};
        (job.request,result)
    }
}
