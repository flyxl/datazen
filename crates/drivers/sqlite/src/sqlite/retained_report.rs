//! Retained read-only label/value report projection. Not a raw SQL entrypoint.
use super::retained_main_connection::{acquire_exact_main, begin_exact_main_on};
use super::retained_projection_identity::{ProjectionMainProof, ReportSourceState};
use datazen_driver_api::{schema_objects::{quote_ident, sql_string}, ConnectionHandle, DatabaseDriver, DriverError};
use datazen_driver_api::retained_report::{ReportNumber, ReportRow, ReportSelect, RetainedReportRead, SOURCE_NEEDS_INITIALIZATION};
use libsqlite3_sys as ffi;
use sqlx::Row;
use futures_util::TryStreamExt;
use std::{ffi::{c_char,c_int,c_void,CStr,CString},ptr,sync::Arc,time::{Duration,Instant}};

const BUDGET: Duration = Duration::from_millis(500);
const LABEL_BYTES: usize = 1024;
fn refuse() -> DriverError {
    DriverError::NotSupported("The retained label/value report is unavailable.".into())
}

pub(super) fn require_ready(source: ReportSourceState) -> Result<(), DriverError> {
    match source {
        ReportSourceState::Ready=>Ok(()),
        ReportSourceState::NeedsInitialization=>Err(DriverError::NotSupported(SOURCE_NEEDS_INITIALIZATION.into())),
        ReportSourceState::Unverifiable=>Err(refuse()),
    }
}

pub struct SqliteRetainedReport {
    driver: Arc<dyn DatabaseDriver>,
    handle_id: String,
    pool_id: String,
    proof: ProjectionMainProof,
}

/// Captured by the driver from the VFS attached to the existing pool.
pub(super) struct SqliteReportSource {
    // Keep the matched inode alive for the lifetime of this source so deletion
    // followed by filesystem inode reuse cannot retarget a long-lived token.
    _pin: same_file::Handle,
    driver: Arc<dyn DatabaseDriver>,
    handle_id: String,
    pool_id: String,
    identity: String,
}

pub(super) async fn retain_source(
    driver: Arc<dyn DatabaseDriver>, handle: &ConnectionHandle,
) -> Result<SqliteReportSource, DriverError> {
    tokio::time::timeout(BUDGET, async {
        use std::{hash::Hash, os::unix::{ffi::OsStrExt, fs::OpenOptionsExt}};
        // SQLx returns a dropped catalog checkout asynchronously. Wait only
        // for an already-open pool member; never use acquire(), which could
        // establish a replacement physical connection. The outer deadline
        // bounds the wait and all non-busy failures remain terminal.
        let (_, mut connection) = loop {
            match acquire_exact_main(&driver, handle).await {
                Err(DriverError::PoolExhausted) => tokio::time::sleep(Duration::from_millis(2)).await,
                result => break result?,
            }
        };
        let (pin, identity, proof) = {
            let mut raw = connection.lock_handle().await.map_err(|_| refuse())?;
            let db = raw.as_raw_handle().as_ptr();
            // No SQL, opening another pool, or second physical checkout.
            let fname = unsafe { ffi::sqlite3_db_filename(db, c"main".as_ptr()) };
            if fname.is_null() { return Err(refuse()); }
            let path = std::ffi::OsStr::from_bytes(unsafe { CStr::from_ptr(fname) }.to_bytes());
            let file = std::fs::OpenOptions::new().read(true)
                .custom_flags(libc::O_PATH | libc::O_CLOEXEC | libc::O_NOFOLLOW)
                .open(path).map_err(|_| refuse())?;
            if !file.metadata().map_err(|_|refuse())?.is_file() { return Err(refuse()); }
            let pin = same_file::Handle::from_file(file).map_err(|_| refuse())?;
            let mut hash = super::FileIdentityHasher::default();
            pin.hash(&mut hash);
            let identity = serde_json::json!({"driver":"sqlite","fileId":hash.0}).to_string();
            let proof = unsafe { ProjectionMainProof::establish(db, &identity) }
                .filter(ProjectionMainProof::still_current).ok_or_else(refuse)?;
            (pin, identity, proof)
        };
        connection.return_to_pool().await;
        if !proof.still_current() { return Err(refuse()); }
        Ok(SqliteReportSource {
            driver, handle_id: handle.id.clone(), pool_id: handle.pool_id.clone(),
            identity, _pin: pin,
        })
    }).await.map_err(|_| refuse())?
}

#[async_trait::async_trait]
impl datazen_driver_api::retained_report::RetainedReportSource for SqliteReportSource {
    async fn open(&self, handle: &ConnectionHandle) -> Result<Box<dyn RetainedReportRead>, DriverError> {
        if self.handle_id != handle.id || self.pool_id != handle.pool_id {
            return Err(refuse());
        }
        let report = open_retained_report(Arc::clone(&self.driver), handle, &self.identity).await?;
        Ok(Box::new(report))
    }
}

/// Driver factory glue. `expected_identity` must be from the selected live
/// connection's existing file observation, never a newly resolved pathname.
pub async fn open_retained_report(driver: Arc<dyn DatabaseDriver>, handle: &ConnectionHandle,
    expected_identity: &str) -> Result<SqliteRetainedReport, DriverError> {
    tokio::time::timeout(BUDGET, async {
        let (_,mut connection) = acquire_exact_main(&driver,handle).await?;
        let proof = {
            let mut raw = connection.lock_handle().await.map_err(|_|refuse())?;
            let db=raw.as_raw_handle().as_ptr();
            let proof=unsafe { ProjectionMainProof::establish(db,expected_identity) }
                .filter(ProjectionMainProof::still_current).ok_or_else(refuse)?;
            require_ready(unsafe {proof.report_source_state(db)})?;
            proof
        };
        // Drop alone schedules an asynchronous return; a one-connection
        // pool would immediately say Busy when the same run reborrows it.
        connection.return_to_pool().await;
        if !proof.still_current() { return Err(refuse()); }
        Ok(SqliteRetainedReport {driver,handle_id:handle.id.clone(),pool_id:handle.pool_id.clone(),proof})
    }).await.map_err(|_|refuse())?
}

fn identifier(s:&str)->bool {
    !s.is_empty() && s.len()<=255 && !s.as_bytes().contains(&0)
}

#[async_trait::async_trait]
impl RetainedReportRead for SqliteRetainedReport {
    fn into_display(self: Box<Self>) -> Option<Box<dyn datazen_driver_api::retained_report::RetainedReportDisplay>> {
        self.proof.into_display()
    }

    async fn preview_scalar_columns(&self, handle: &ConnectionHandle,
        plan: &datazen_driver_api::retained_report::ScalarReportProjection) -> Result<Vec<String>, DriverError> {
        if self.handle_id != handle.id || self.pool_id != handle.pool_id { return Err(refuse()); }
        let additional = plan.additional.iter().map(String::as_str).collect::<Vec<_>>();
        super::retained_projection::preview_scalar_projection(
            &self.driver, handle, &plan.table, &plan.primary_key, &additional, plan.limit, &self.proof,
        ).await
    }

    async fn read_scalar_table(
        self: Box<Self>, handle: &ConnectionHandle,
        plan: &datazen_driver_api::retained_report::ScalarReportProjection,
    ) -> Result<datazen_driver_api::retained_report::RetainedScalarTableReceipt, DriverError> {
        use datazen_driver_api::retained_report::{ScalarReportTable, RetainedScalarTableReceipt};
        if self.handle_id != handle.id || self.pool_id != handle.pool_id ||
            plan.additional.len() > 7 || !self.proof.still_current() { return Err(refuse()); }
        let additional = plan.additional.iter().map(String::as_str).collect::<Vec<_>>();
        let rows = super::retained_projection::read_scalar_projection(
            &self.driver, handle, &plan.table, &plan.primary_key, &additional,
            plan.limit, &self.proof,
        ).await?;
        let columns = std::iter::once(&plan.primary_key).chain(&plan.additional).cloned().collect();
        if !self.proof.still_current() { return Err(refuse()); }
        Ok(RetainedScalarTableReceipt { table: ScalarReportTable { columns, rows }, reader: self })
    }

    async fn read_integer_table(
        self: Box<Self>, handle: &ConnectionHandle,
        plan: &datazen_driver_api::retained_report::IntegerReportProjection,
    ) -> Result<datazen_driver_api::retained_report::RetainedTableReceipt, DriverError> {
        use datazen_driver_api::retained_report::{IntegerReportTable, RetainedTableReceipt};
        if self.handle_id != handle.id || self.pool_id != handle.pool_id ||
            plan.additional.len() > 7 || !self.proof.still_current() { return Err(refuse()); }
        let additional = plan.additional.iter().map(String::as_str).collect::<Vec<_>>();
        let result = super::retained_projection::read_projection_guarded(
            &self.driver, handle, &plan.table, &plan.primary_key, &additional,
            plan.limit, &self.proof, true, || {},
        ).await?;
        let columns = std::iter::once(&plan.primary_key).chain(&plan.additional).cloned().collect();
        let rows = result.into_iter().map(|row| {
            std::iter::once(Some(row.primary_key)).chain(row.values).collect()
        }).collect();
        if !self.proof.still_current() { return Err(refuse()); }
        Ok(RetainedTableReceipt { table: IntegerReportTable { columns, rows }, reader: self })
    }

    fn still_current(&self) -> bool { self.proof.still_current() }

    fn current_history_identity(&self) -> Option<[u8; 32]> { self.proof.current_history_identity() }


    async fn read(&self, handle: &ConnectionHandle, plan: &ReportSelect)->Result<Vec<ReportRow>,DriverError>{
        if self.handle_id!=handle.id || self.pool_id!=handle.pool_id || !self.proof.still_current() {
            return Err(refuse());
        }
        let deadline=Instant::now()+BUDGET;
        tokio::time::timeout(BUDGET,async {
            let (_,mut conn)=acquire_exact_main(&self.driver,handle).await?;
            {
                let mut raw=conn.lock_handle().await.map_err(|_|refuse())?;
                require_ready(unsafe {self.proof.report_source_state(raw.as_raw_handle().as_ptr())})?;
            }
            let result = match plan {
                ReportSelect::Literal(row) => {
                    if row.label.len()>LABEL_BYTES || row.label.as_bytes().contains(&0)
                        || matches!(row.value,ReportNumber::Real(n) if !n.is_finite()) {
                        return Err(refuse());
                    }
                    // A constant SELECT does not itself lock main. Establish a
                    // read snapshot using fixed metadata on this exact handle.
                    let mut tx=sqlx::Transaction::<sqlx::Sqlite>::begin(&mut *conn,None).await.map_err(|_|refuse())?;
                    let result=async {
                        sqlx::query_scalar::<_,i64>("PRAGMA main.schema_version")
                            .fetch_one(&mut *tx).await.map_err(|_|refuse())?;
                        let mut raw=tx.lock_handle().await.map_err(|_|refuse())?;
                        execute(raw.as_raw_handle().as_ptr(), &self.proof,deadline,
                            c"SELECT ?1 AS label, ?2 AS value",None,Some(row),1)
                    }.await;
                    tx.rollback().await.map_err(|_|refuse())?;
                    if !self.proof.still_current() {return Err(refuse());}
                    result
                }
                ReportSelect::Columns{table,label,value,limit} => {
                    if ![table,label,value].into_iter().all(|n|identifier(n)) || !(1..=256).contains(limit) {
                        return Err(refuse());
                    }
                    let quote=|n:&str|quote_ident("sqlite", n);
                    let sql=CString::new(format!("SELECT {} AS label, {} AS value FROM main.{} ORDER BY 1, 2 LIMIT {}",
                        quote(label),quote(value),quote(table),limit)).map_err(|_|refuse())?;
                    let mut tx=begin_exact_main_on(&mut *conn,table).await?;
                    // SQLite can interpret a missing double-quoted column as
                    // a string literal. Check schema before admitting it, and
                    // reject generated/hidden columns, including virtual ones.
                    let result=async {
                        let pragma=format!("PRAGMA main.table_xinfo({})", sql_string(table));
                        let (mut found_label,mut found_value)=(false,false);
                        {
                            let mut rows=sqlx::query(&pragma).fetch(&mut *tx);
                            while let Some(row)=rows.try_next().await.map_err(|_|refuse())? {
                                if Instant::now()>=deadline || !self.proof.still_current() {return Err(refuse());}
                                let name=row.try_get::<&str,_>("name").map_err(|_|refuse())?;
                                let hidden=row.try_get::<i64,_>("hidden").map_err(|_|refuse())?;
                                if hidden==0 {
                                    found_label|=name==label;
                                    found_value|=name==value;
                                }
                            }
                        }
                        if !found_label || !found_value {return Err(refuse());}
                        let mut raw=tx.lock_handle().await.map_err(|_|refuse())?;
                        execute(raw.as_raw_handle().as_ptr(),&self.proof,deadline,&sql,
                            Some((table,label,value)),None,usize::from(*limit))
                    }.await;
                    tx.rollback().await.map_err(|_|refuse())?;
                    if !self.proof.still_current() {return Err(refuse());}
                    result
                }
            };
            // A successful rollback leaves the checkout reusable. Await the
            // return before reporting completion to the next protected action.
            conn.return_to_pool().await;
            result
        }).await.map_err(|_|refuse())?
    }
}

struct Scope<'a> {
    proof:&'a ProjectionMainProof,
    deadline:Instant,
    columns:Option<(&'a str,&'a str,&'a str)>,
}
impl Scope<'_> {
    fn current(&self)->bool {Instant::now()<self.deadline && self.proof.still_current()}
}

unsafe extern "C" fn authorize(ctx:*mut c_void, action:c_int, a:*const c_char,
    b:*const c_char, db:*const c_char, source:*const c_char)->c_int {
    if ctx.is_null() || !source.is_null() {return ffi::SQLITE_DENY;}
    let scope=unsafe {&*(ctx.cast::<Scope<'_>>())};
    if !scope.current() {return ffi::SQLITE_DENY;}
    let eq=|s:*const c_char,t:&str| !s.is_null() && unsafe{CStr::from_ptr(s).to_bytes()==t.as_bytes()};
    match (action,scope.columns) {
        (ffi::SQLITE_SELECT,_)=>ffi::SQLITE_OK,
        (ffi::SQLITE_READ,Some((table,label,value))) if eq(db,"main") && eq(a,table)
            && (eq(b,label)||eq(b,value))=>ffi::SQLITE_OK,
        _=>ffi::SQLITE_DENY,
    }
}

unsafe extern "C" fn progress(ctx:*mut c_void)->c_int {
    i32::from(ctx.is_null() || !unsafe {&*(ctx.cast::<Scope<'_>>())}.current())
}

struct Callbacks {db:*mut ffi::sqlite3, stmt:*mut ffi::sqlite3_stmt}
impl Drop for Callbacks {
    fn drop(&mut self){
        unsafe {
            ffi::sqlite3_finalize(self.stmt);
            ffi::sqlite3_set_authorizer(self.db,None,ptr::null_mut());
            ffi::sqlite3_progress_handler(self.db,0,None,ptr::null_mut());
        }
    }
}

fn execute(db:*mut ffi::sqlite3,proof:&ProjectionMainProof,deadline:Instant,sql:&CStr,
    columns:Option<(&str,&str,&str)>,literal:Option<&ReportRow>,limit:usize)->Result<Vec<ReportRow>,DriverError> {
    let mut scope=Scope{proof,deadline,columns};
    let ctx=(&mut scope as *mut Scope<'_>).cast();
    // No await while the raw handle and callbacks are live; actual attachment
    // identity is checked around prepare and every step, including DONE.
    unsafe {
        if !scope.current() || !proof.matches_locked_handle(db)
            || ffi::sqlite3_set_authorizer(db,Some(authorize),ctx)!=ffi::SQLITE_OK {
            return Err(refuse());
        }
        let mut guard=Callbacks{db,stmt:ptr::null_mut()};
        ffi::sqlite3_progress_handler(db,40,Some(progress),ctx);
        let mut tail=ptr::null();
        if ffi::sqlite3_prepare_v3(db,sql.as_ptr(),-1,ffi::SQLITE_PREPARE_NO_VTAB,&mut guard.stmt,&mut tail)!=ffi::SQLITE_OK
            || guard.stmt.is_null() || tail!=sql.as_ptr().add(sql.to_bytes().len())
            || !scope.current() || !proof.matches_locked_handle(db)
            || ffi::sqlite3_stmt_readonly(guard.stmt)!=1 || ffi::sqlite3_column_count(guard.stmt)!=2
            || ffi::sqlite3_bind_parameter_count(guard.stmt)!=(if literal.is_some(){2}else{0}) {
            return Err(refuse());
        }
        if let Some(row)=literal {
            if ffi::sqlite3_bind_text(guard.stmt,1,row.label.as_ptr().cast(),row.label.len() as c_int,ffi::SQLITE_TRANSIENT())!=ffi::SQLITE_OK {return Err(refuse());}
            if match row.value {
                ReportNumber::Integer(n)=>ffi::sqlite3_bind_int64(guard.stmt,2,n),
                ReportNumber::Real(n)=>ffi::sqlite3_bind_double(guard.stmt,2,n),
            } != ffi::SQLITE_OK {return Err(refuse());}
        }
        let mut rows=Vec::new();
        loop {
            if !scope.current() || !proof.matches_locked_handle(db) {return Err(refuse());}
            let status=ffi::sqlite3_step(guard.stmt);
            if !scope.current() || !proof.matches_locked_handle(db) {return Err(refuse());}
            if status==ffi::SQLITE_DONE {return Ok(rows);}
            if status!=ffi::SQLITE_ROW || rows.len()>=limit || ffi::sqlite3_column_type(guard.stmt,0)!=ffi::SQLITE_TEXT {
                return Err(refuse());
            }
            let ptr=ffi::sqlite3_column_text(guard.stmt,0);
            let len=ffi::sqlite3_column_bytes(guard.stmt,0);
            if ptr.is_null() || !(0..=LABEL_BYTES as c_int).contains(&len) {return Err(refuse());}
            let label=std::str::from_utf8(std::slice::from_raw_parts(ptr,len as usize))
                .map_err(|_|refuse())?.to_owned();
            let value=match ffi::sqlite3_column_type(guard.stmt,1) {
                ffi::SQLITE_INTEGER=>ReportNumber::Integer(ffi::sqlite3_column_int64(guard.stmt,1)),
                ffi::SQLITE_FLOAT=>{
                    let n=ffi::sqlite3_column_double(guard.stmt,1);
                    if !n.is_finite() {return Err(refuse());}
                    ReportNumber::Real(n)
                }
                _=>return Err(refuse()),
            };
            rows.push(ReportRow{label,value});
        }
    }
}

