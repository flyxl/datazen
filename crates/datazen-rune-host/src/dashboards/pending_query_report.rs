//! A pending SQL recipe is configuration, not a capture or a Workflow.
//! Saving this record cannot schedule work or populate any execution history.
const MAX_SQL_BYTES: usize = 4096;

#[derive(Clone,serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct Recipe {
    version:u32,
    pub(super) board_id:String,
    pub(super) board_birth:String,
    pub(super) widget_id:String,
    pub(super) recipe_id:String,
    revision:String,
    connection:String,
    profile_binding:String,
    sql:String,
}
impl Recipe {
    pub(super) fn structurally_valid(&self)->bool {
        let id=|s:&str| uuid::Uuid::parse_str(s).is_ok_and(|u|u.get_version_num()==4 && u.to_string()==s);
        self.version==1 && id(&self.recipe_id) && id(&self.revision) && id(&self.widget_id)
            && !self.connection.is_empty() && self.connection.len()<=256
            && self.profile_binding.len()==64 && self.profile_binding.bytes().all(|b|b.is_ascii_hexdigit())
            && chrono::DateTime::parse_from_rfc3339(&self.board_birth).is_ok()
            && valid_sql_shape(&self.sql)
    }
}
pub(crate) fn valid_sql_shape(sql:&str)->bool {
    sql.len()<=MAX_SQL_BYTES && !sql.trim().is_empty()
        && !sql.chars().any(|c|c.is_control()&&!matches!(c,'\r'|'\n'|'\t'))
}

#[cfg(all(target_os="linux",feature="native-workflow-widget-run"))]
pub(crate) fn projection_binding(profile:[u8;32],main:&str,connection:&str,sql:&str)->Option<String> {
    use sha2::{Digest,Sha256};
    if !valid_sql_shape(sql) {return None;}
    super::workflow_projection_recipe::parse_pending(sql)?;
    let mut hash=Sha256::new();
    hash.update(b"datazen-pending-guarded-query-v1");
    hash.update(profile);
    for part in [main,connection,sql] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    Some(format!("{:x}",hash.finalize()))
}

#[cfg(all(target_os="linux",feature="native-workflow-widget-run"))]
impl super::FileDashboardStore {
    pub(super) fn pending_projection(&self, board:&str,widget:&str,recipe:&str,profile:[u8;32],main:&str)
        ->Option<([u8;32],[u8;32],String,String)> {
        use sha2::{Digest,Sha256};
        let doc=self.state.lock().ok()?;
        if !self.known_board_shape || !Self::catalog_is_valid(&doc) {return None;}
        let row=doc.pending_query_reports.iter().find(|r|r.board_id==board && r.widget_id==widget && r.recipe_id==recipe)?;
        let (_,raw,_)=self.rename_disk_snapshot(false).ok()?;
        super::native_widget_edit::verified(&raw,&doc).ok()?;
        doc.dashboards.iter().find(|b|b.id==board && b.enabled)?;
        let widget_row=doc.widgets.iter().find(|w|w.id==widget && w.enabled)?;
        chrono::DateTime::parse_from_rfc3339(&widget_row.created_at).ok()?;
        if projection_binding(profile,main,&row.connection,&row.sql).as_deref()!=Some(row.profile_binding.as_str()) {
            return None;
        }
        let birth=serde_json::to_vec(&("datazen-pending-sql-report-birth-v1",board,&row.board_birth,widget,&widget_row.created_at,recipe)).ok()?;
        let revision=serde_json::to_vec(&("datazen-pending-sql-report-revision-v1",&row.revision,&row.sql,&row.profile_binding)).ok()?;
        Some((Sha256::digest(birth).into(),Sha256::digest(revision).into(),row.connection.clone(),row.sql.clone()))
    }
}

#[cfg(all(target_os="linux",feature="native-workflow-widget-run"))]
mod author {
    use super::*;
    use crate::dashboards::{
        FileDashboardStore, ViewMode, dashboard_rules, host_scope, visible_workflow_widget,
        native_widget_edit::{ReportLease,append_report_row,error,patched,verified},
    };
    use datazen_ui_api::native_dashboard_widget_edit::{Error,PendingTarget,validate_title};
    use serde_json::value::RawValue;

    pub(crate) struct PendingLease {
        disk:ReportLease,
        pub(crate) original:Option<(String,String)>, // SQL, profile binding; never a capture.
        target:PendingTarget,
    }

    impl FileDashboardStore {
        pub(crate) fn prepare_pending_query(&self,target:PendingTarget)
            ->Result<(PendingLease,String,String),Error> {
            let disk=self.prepare_manual_report(&host_scope(),&target.board)?;
            let live=self.state.lock().map_err(|_|Error::Unavailable)?;
            verified(&disk.raw,&live)?;
            let (title,sql,original)=if let Some(wid)=&target.widget {
                let row=live.widgets.iter().find(|w|w.id==*wid && w.dashboard_id==target.board && w.enabled)
                    .ok_or(Error::Stale)?;
                let recipe=live.pending_query_reports.iter().find(|r|r.widget_id==*wid && r.board_id==target.board
                    && r.recipe_id==row.workflow_id).ok_or(Error::Stale)?;
                (row.title.clone(),recipe.sql.clone(),Some((recipe.sql.clone(),recipe.profile_binding.clone())))
            } else {(String::new(),String::new(),None)};
            Ok((PendingLease {disk,original,target},title,sql))
        }

        pub(crate) fn commit_pending_query(&self,lease:PendingLease,connection:&str,profile_binding:&str,
            title:&str,sql:&str,eligible:impl FnOnce()->bool)->Result<String,Error> {
            validate_title(title)?;
            if !valid_sql_shape(sql) {return Err(Error::Refused);}
            let target=lease.target;let lease=lease.disk;
            let mut doc=self.state.lock().map_err(|_|Error::Unavailable)?;
            if !self.known_board_shape || !Self::catalog_is_valid(&doc) {return Err(Error::Refused);}
            verified(&lease.raw,&doc)?;
            let board=doc.dashboards.iter().find(|b|b.id==target.board && b.enabled).ok_or(Error::Stale)?;
            let mut next=doc.clone();
            let (widget_id,disk)=if let Some(wid)=target.widget {
                let i=next.widgets.iter().position(|w|w.id==wid && w.dashboard_id==board.id && w.enabled)
                    .ok_or(Error::Stale)?;
                let recipe_index=next.pending_query_reports.iter().position(|r|r.widget_id==wid && r.board_id==board.id
                    && r.recipe_id==next.widgets[i].workflow_id && r.connection==connection).ok_or(Error::Stale)?;
                let row=&mut next.widgets[i];
                let recipe=&mut next.pending_query_reports[recipe_index];
                // A no-op still checks physical disk against the opening
                // lease. No publish or revision change.
                if row.title==title.trim() && recipe.sql==sql && recipe.profile_binding==profile_binding {
                    let (_,current,m)=self.rename_disk_snapshot(false).map_err(error)?;
                    use std::os::unix::fs::MetadataExt;
                    if current!=lease.raw || (m.dev(),m.ino(),m.mode())!=(lease.metadata.dev(),lease.metadata.ino(),lease.metadata.mode())
                        || !eligible() {return Err(Error::Stale);}
                    return Ok(wid);
                }
                if recipe.sql!=sql || recipe.profile_binding!=profile_binding {
                    recipe.revision=uuid::Uuid::new_v4().to_string();
                    recipe.profile_binding=profile_binding.to_owned();
                    recipe.sql=sql.to_owned();
                }
                row.title=title.trim().to_owned();
                row.updated_at=chrono::Utc::now().to_rfc3339();
                let disk=patched(&lease.raw,i,&wid,&row.title,&row.updated_at)?;
                (wid,replace_recipe(disk.get(),recipe_index,recipe)?)
            } else {
                let mut rows:Vec<_>=doc.widgets.iter().filter(|w|w.dashboard_id==board.id).collect();
                rows.sort_by_key(|w|w.sort_order);
                let order=rows.last().map_or(Some(0),|r|r.sort_order.checked_add(1)).ok_or(Error::Refused)?;
                let widgets=rows.into_iter().map(dashboard_rules::widget_from_record)
                    .collect::<Result<Vec<_>,_>>().map_err(|_|Error::Refused)?;
                if widgets.iter().any(|w|w.layout.y.checked_add(w.layout.h).and_then(|y|y.checked_add(4)).is_none()) {
                    return Err(Error::Refused);
                }
                let board=dashboard_rules::dashboard_from_record(board,widgets);
                let recipe_id=uuid::Uuid::new_v4().to_string();
                let mut widget=visible_workflow_widget(&board,&recipe_id,title.trim().into(),ViewMode::Table,None);
                widget.chart_config=None;
                let row=dashboard_rules::widget_to_record(&widget,&board.id,order);
                let recipe=Recipe {version:1,board_id:board.id,board_birth:board.created_at,widget_id:widget.id.clone(),recipe_id,
                    revision:uuid::Uuid::new_v4().to_string(),connection:connection.into(),
                    profile_binding:profile_binding.into(),sql:sql.into()};
                let disk=append_report_row(&lease.raw,"widgets",&row)?;
                let disk=if next.pending_query_reports.is_empty() && !has_pending_field(disk.get())? {
                    append_first_recipe(disk.get(),&recipe)?
                } else {append_report_row(disk.get().as_bytes(),"pending_query_reports",&recipe)?};
                next.widgets.push(row);next.pending_query_reports.push(recipe);
                (widget.id,disk)
            };
            if !Self::catalog_is_valid(&next) {return Err(Error::Refused);}
            verified(disk.get().as_bytes(),&next)?;
            self.publish_checked_document(&lease.original,&lease.raw,&lease.metadata,&disk,eligible).map_err(error)?;
            *doc=next;
            Ok(widget_id)
        }
    }

    fn has_pending_field(raw:&str)->Result<bool,Error> {
        let fields:std::collections::BTreeMap<String,&RawValue>=serde_json::from_str(raw).map_err(|_|Error::Refused)?;
        Ok(fields.contains_key("pending_query_reports"))
    }

    fn append_first_recipe(raw:&str,recipe:&Recipe)->Result<Box<RawValue>,Error> {
        let end=raw.trim_end().len().checked_sub(1).ok_or(Error::Refused)?;
        if raw.as_bytes().get(end)!=Some(&b'}') {return Err(Error::Refused);}
        let row=serde_json::to_string(recipe).map_err(|_|Error::Refused)?;
        let mut out=raw.to_owned();
        out.insert_str(end,&format!(",\"pending_query_reports\":[{row}]"));
        RawValue::from_string(out).map_err(|_|Error::Refused)
    }

    fn replace_recipe(raw:&str,index:usize,recipe:&Recipe)->Result<Box<RawValue>,Error> {
        #[derive(serde::Deserialize)]
        struct Envelope<'a> {#[serde(borrow)] pending_query_reports:Vec<&'a RawValue>}
        let env:Envelope=serde_json::from_str(raw).map_err(|_|Error::Refused)?;
        let row=env.pending_query_reports.get(index).ok_or(Error::Stale)?.get();
        let start=(row.as_ptr() as usize).checked_sub(raw.as_ptr() as usize).ok_or(Error::Refused)?;
        let end=start.checked_add(row.len()).ok_or(Error::Refused)?;
        if raw.get(start..end)!=Some(row) {return Err(Error::Refused);}
        let mut out=raw.to_owned();
        out.replace_range(start..end,&serde_json::to_string(recipe).map_err(|_|Error::Refused)?);
        RawValue::from_string(out).map_err(|_|Error::Refused)
    }
}
#[cfg(all(target_os="linux",feature="native-workflow-widget-run"))]
pub(crate) use author::PendingLease;

#[cfg(all(test,target_os="linux",feature="native-workflow-widget-run"))]
mod tests {
    use super::*;
    use crate::dashboards::{DashboardDocument,FileDashboardStore,FileWorkflowStore,dashboard_rules,empty_dashboard,host_scope};
    use datazen::dashboard::domain::repository::DashboardRepository;
    use datazen_ui_api::{NativeDashboardWidgetSource,native_dashboard_widget_edit::{Error,PendingTarget}};
    use std::fs;

    #[test]
    fn pending_save_edit_and_legacy_calls_never_fabricate_or_inherit_capture() {
        let root=tempfile::tempdir().unwrap();
        let path=root.path().join("dashboards.json");
        let wpath=root.path().join("workflows.json");
        fs::write(&wpath,b"[]").unwrap();
        let board=dashboard_rules::dashboard_to_record(&empty_dashboard("board","Fixture"));
        let original=DashboardDocument {dashboards:vec![board.clone()],..DashboardDocument::default()};
        fs::write(&path,serde_json::to_vec(&original).unwrap()).unwrap();
        let store=FileDashboardStore::open(&path).unwrap();
        let open_new=||store.prepare_pending_query(PendingTarget {board:"board".into(),widget:None}).unwrap().0;
        let unmodified=fs::read(&path).unwrap();
        drop(open_new());
        assert_eq!(fs::read(&path).unwrap(),unmodified);
        assert_eq!(store.commit_pending_query(open_new(),"conn",&"a".repeat(64),"Draft","SELECT 1",||false),Err(Error::Stale));
        assert_eq!(fs::read(&path).unwrap(),unmodified);
        let id=store.commit_pending_query(open_new(),"conn",&"a".repeat(64),"Draft","SELECT 1",||true).unwrap();
        let saved=fs::read(&path).unwrap();
        let original_revision={
            let doc:DashboardDocument=serde_json::from_slice(&saved).unwrap();
            assert!(doc.query_captures.is_empty() && doc.workflow_captures.is_empty());
            doc.pending_query_reports[0].revision.clone()
        };
        let owner=FileWorkflowStore::open(&wpath).unwrap();
        let read=store.read_native_dashboard(&owner,"board").unwrap().unwrap();
        assert_eq!(read.widgets[0].source,NativeDashboardWidgetSource::PendingQueryReport);
        assert!(read.widgets[0].captured_run_id.is_none());
        assert!(store.query_run_scope("board",&id,&read.widgets[0].workflow_id).is_none());
        let open_edit=||store.prepare_pending_query(PendingTarget {board:"board".into(),widget:Some(id.clone())}).unwrap().0;
        assert_eq!(store.commit_pending_query(open_edit(),"conn",&"a".repeat(64),"Draft","SELECT 1",||true),Ok(id.clone()));
        assert_eq!(fs::read(&path).unwrap(),saved);
        let stale=open_edit();
        assert_eq!(store.commit_pending_query(open_edit(),"conn",&"b".repeat(64),"Draft","SELECT 2",||true),Ok(id.clone()));
        assert_eq!(store.commit_pending_query(stale,"conn",&"a".repeat(64),"Old","SELECT 1",||true),Err(Error::Stale));
        let updated=fs::read(&path).unwrap();
        let parsed:DashboardDocument=serde_json::from_slice(&updated).unwrap();
        let new=&parsed.pending_query_reports[0];
        assert_ne!(new.revision,original_revision);
        assert_eq!(new.sql,"SELECT 2");
        assert!(parsed.query_captures.is_empty() && parsed.workflow_captures.is_empty());
        let mut bad=parsed.widgets[0].clone();
        bad.workflow_id="unrelated existing capture".into();
        assert!(store.upsert_widget_row(&host_scope(),&bad).is_err());
        assert_eq!(fs::read(&path).unwrap(),updated);
        let mut harmless=board.clone(); harmless.name="updated board title".into();
        store.upsert_dashboard_row(&host_scope(),&harmless).unwrap();
        let reopened=FileDashboardStore::open(&path).unwrap();
        assert_eq!(reopened.read_native_dashboard(&owner,"board").unwrap().unwrap().widgets[0].source,
            NativeDashboardWidgetSource::PendingQueryReport);
        assert_eq!(reopened.prepare_pending_query(PendingTarget {board:"board".into(),widget:Some(id)}).unwrap().2,"SELECT 2");
        assert_eq!(fs::read(&wpath).unwrap(),b"[]");
    }
}
