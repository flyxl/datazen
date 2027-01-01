use super::*;

impl datazen_ui_api::ports::QueryPort for LiveAdapter {
    fn editor_statement_ranges(
        &self,
        sql: &str,
    ) -> Option<Result<Vec<std::ops::Range<usize>>, String>> {
        let driver = self.session.lock().ok()?.driver.clone()?;
        if !local_db::supports(&driver.driver_type()) {
            return None;
        }
        Some(datazen_driver_bundle::file::statement_ranges(sql).map_err(|error| error.to_string()))
    }

    #[cfg(feature = "native-sql-formatter")]
    fn native_sql_format_context(
        &self,
    ) -> Option<datazen_ui_api::native_sql_format::NativeSqlFormatContext> {
        self.local_format_context()
    }

    #[cfg(feature = "native-sql-formatter")]
    fn begin_native_sql_format(
        &mut self,
        request: datazen_ui_api::native_sql_format::NativeSqlFormatRequest,
    ) -> Result<(), datazen_ui_api::native_sql_format::NativeSqlFormatError> {
        self.begin_local_format(request)
    }

    #[cfg(feature = "native-sql-formatter")]
    fn poll_native_sql_format(
        &mut self,
    ) -> Option<datazen_ui_api::native_sql_format::NativeSqlFormatDelivery> {
        self.poll_local_format()
    }

    #[cfg(feature = "native-sql-formatter")]
    fn cancel_native_sql_format(&mut self, generation: u64) {
        self.cancel_local_format(generation);
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn supports_native_query_regex(&self) -> bool {
        self.native_regex.as_ref().is_some_and(|w| w.available())
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn begin_native_query_regex(
        &mut self,
        request: datazen_ui_api::native_query_regex::Request,
    ) -> Result<(), datazen_ui_api::native_query_regex::Error> {
        self.native_regex
            .as_mut()
            .ok_or(datazen_ui_api::native_query_regex::Error::Unavailable)?
            .submit(request)
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn poll_native_query_regex(&mut self) -> Option<datazen_ui_api::native_query_regex::Delivery> {
        self.native_regex
            .as_mut()?
            .poll()
            .map(|(id, result)| datazen_ui_api::native_query_regex::Delivery { id, result })
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn cancel_native_query_regex(&mut self, id: u64) {
        if let Some(w) = self.native_regex.as_mut() {
            w.cancel(id);
        }
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn begin_native_regex_marks(
        &mut self,
        request: datazen_ui_api::native_query_regex::MarkRequest,
    ) -> Result<(), datazen_ui_api::native_query_regex::Error> {
        // Lazy separate lane: passive work never consumes the command slot.
        if self.regex_marks.is_none() {
            self.regex_marks = live_regex::Supervisor::new("query-marks-supervisor");
        }
        self.regex_marks
            .as_mut()
            .ok_or(datazen_ui_api::native_query_regex::Error::Unavailable)?
            .submit(request)
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn poll_native_regex_marks(
        &mut self,
    ) -> Option<datazen_ui_api::native_query_regex::MarkDelivery> {
        self.regex_marks
            .as_mut()?
            .poll()
            .map(|(id, result)| datazen_ui_api::native_query_regex::MarkDelivery { id, result })
    }

    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    fn cancel_native_regex_marks(&mut self, id: u64) {
        if let Some(w) = self.regex_marks.as_mut() {
            w.cancel(id);
        }
    }

    fn supports_native_query_stop(&self) -> bool {
        true
    }

    fn supports_native_query_transactions(&self) -> bool {
        true
    }

    fn supports_native_query_script(&self) -> bool {
        self.session
            .lock()
            .is_ok_and(|live| live.query_editor().is_some())
    }

    fn begin_native_query_script(&mut self, generation: u32, sql: String) -> bool {
        self.begin_native_query_script_with_history(generation, sql, None)
    }

    fn begin_native_query_script_with_history(
        &mut self,
        generation: u32,
        sql: String,
        history_sql: Option<String>,
    ) -> bool {
        let session = {
            let Ok(live) = self.session.lock() else {
                return false;
            };
            if live.query_editor().is_none() {
                return false;
            }
            QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&live))
        };
        self.enqueue_query(generation, sql, history_sql, true, None, session)
    }

    fn native_query_tool_target(&self) -> Option<datazen_ui_api::NativeQueryToolTarget> {
        let session = self.session.lock().ok()?;
        if !session.is_open() || session.kv_epoch.is_some() {
            return None;
        }
        let driver = session.driver.as_ref()?;
        driver.query_editor()?;
        let engine = driver.driver_type();
        Some(datazen_ui_api::NativeQueryToolTarget {
            live_generation: session.generation,
            current: datazen_ui_api::NativeQueryDatabase {
                connection_id: session.connection.clone()?,
                database: session.database.clone()?,
            },
            engine,
            connection_read_only: session.read_only,
        })
    }

    fn begin_native_query_tool_read(
        &mut self,
        request: QueryToolReadRequest,
    ) -> Option<QueryToolReadReceiver> {
        let (reply, receiver) = std::sync::mpsc::sync_channel(1);
        self.jobs
            .lock()
            .ok()?
            .send(HostJob::ReadQueryTool { request, reply })
            .ok()?;
        Some(receiver)
    }

    fn native_query_database_context(&self) -> Option<datazen_ui_api::QueryDatabaseContext> {
        let live = self.session.lock().ok()?;
        Some(datazen_ui_api::QueryDatabaseContext {
            current: live.query_database_owner.clone()?,
            choices: live.catalog_databases.clone(),
        })
    }

    fn native_editor_profile(
        &self,
        engine: &str,
    ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
        self.drivers.navigator(engine)
    }

    fn native_from_catalog_target(&self) -> Option<datazen_ui_api::NativeQueryDatabase> {
        let session = self.session.lock().ok()?;
        let editor = session.query_editor()?;
        let database = session
            .database
            .as_deref()
            .or(editor.implicit_database)?
            .to_owned();
        Some(datazen_ui_api::NativeQueryDatabase {
            connection_id: session.connection.clone()?,
            database,
        })
    }

    fn begin_native_query_at(
        &mut self,
        generation: u32,
        sql: String,
        target: datazen_ui_api::NativeQueryDatabase,
        script: bool,
    ) -> bool {
        let (owner, admission) = {
            let Ok(live) = self.session.lock() else {
                return false;
            };
            if !live.allows_query_database(&target) {
                return false;
            }
            (
                ScopedQuery {
                    target,
                    session_generation: live.generation,
                    editor_tab: None,
                    attachment: None,
                },
                QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&live)),
            )
        };
        self.enqueue_query(generation, sql, None, script, Some(owner), admission)
    }

    fn begin_owned_native_query(
        &mut self,
        tab: u32,
        generation: u32,
        sql: String,
        target: datazen_ui_api::NativeQueryDatabase,
        attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
        script: bool,
    ) -> bool {
        self.begin_owned_native_query_with_history(
            tab, generation, sql, target, attachment, script, None,
        )
    }

    fn begin_owned_native_query_with_history(
        &mut self,
        tab: u32,
        generation: u32,
        sql: String,
        target: datazen_ui_api::NativeQueryDatabase,
        attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
        script: bool,
        history_sql: Option<String>,
    ) -> bool {
        let (owner, admission) = {
            let Ok(live) = self.session.lock() else {
                return false;
            };
            if let Some(attachment) = attachment.as_ref() {
                if navigator_objects::attachment(&live).as_ref() != Some(attachment) {
                    return false;
                }
            }
            let Some(snapshot) = QueuedSqlAdmission::snapshot(&live) else {
                return false;
            };
            if !live.allows_editor_query_database(&target) {
                return false;
            }
            let owner = ScopedQuery {
                target,
                session_generation: live.generation,
                editor_tab: Some(tab),
                attachment,
            };
            (owner, QueuedSqlAdmission::ExactSql(Some(snapshot)))
        };
        self.enqueue_query(generation, sql, history_sql, script, Some(owner), admission)
    }

    fn native_query_transaction_open(
        &self,
        tab: u32,
        source: &datazen_ui_api::NativeQueryDatabase,
    ) -> bool {
        let Some(pin) = self.editor_transactions.pin(tab) else {
            return false;
        };
        self.session
            .lock()
            .is_ok_and(|live| pin.generation == live.generation && &pin.target == source)
    }

    fn rollback_native_query_for_switch(
        &mut self,
        tab: u32,
        source: &datazen_ui_api::NativeQueryDatabase,
        database: &str,
    ) -> Option<std::sync::mpsc::Receiver<bool>> {
        let pin = self.editor_transactions.pin(tab)?;
        let target = datazen_ui_api::NativeQueryDatabase {
            connection_id: source.connection_id.clone(),
            database: database.to_owned(),
        };
        if &pin.target != source
            || !self.session.lock().is_ok_and(|live| {
                live.generation == pin.generation && live.allows_editor_query_database(&target)
            })
        {
            return None;
        }
        let (reply, receive) = std::sync::mpsc::channel();
        let confirmation = editor_transactions::Confirmation { pin, target, reply };
        self.jobs
            .lock()
            .ok()?
            .send(HostJob::EndEditorTransaction {
                tab,
                confirmation: Some(confirmation),
            })
            .ok()?;
        Some(receive)
    }

    fn rollback_native_query_transaction(
        &mut self,
        tab: u32,
        source: &datazen_ui_api::NativeQueryDatabase,
    ) -> Option<std::sync::mpsc::Receiver<bool>> {
        let pin = self.editor_transactions.pin(tab)?;
        if &pin.target != source
            || !self.session.lock().is_ok_and(|live| {
                live.generation == pin.generation && live.allows_editor_query_database(source)
            })
        {
            return None;
        }
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .lock()
            .ok()?
            .send(HostJob::RollbackEditorTransaction { tab, pin, reply })
            .ok()?;
        Some(receive)
    }

    fn retire_native_query_transaction(&mut self, tab: u32) {
        if self.editor_transactions.pin(tab).is_some() {
            if let Ok(jobs) = self.jobs.lock() {
                let _ = jobs.send(HostJob::EndEditorTransaction {
                    tab,
                    confirmation: None,
                });
            }
        }
    }

    fn begin_native_query_ask(
        &mut self,
        generation: u32,
        sql: String,
        target: datazen_ui_api::NativeQueryDatabase,
        attachment: datazen_ui_api::native_navigator_objects::Attachment,
        script: bool,
    ) -> bool {
        let (scope, admission) = {
            let Ok(live) = self.session.lock() else {
                return false;
            };
            if navigator_objects::attachment(&live).as_ref() != Some(&attachment) {
                return false;
            }
            let (Some(snapshot), Some(default_database)) =
                (QueuedSqlAdmission::snapshot(&live), live.database.clone())
            else {
                return false;
            };
            let scope = if live.allows_query_database(&target) {
                Some(ScopedQuery {
                    target,
                    session_generation: live.generation,
                    editor_tab: None,
                    attachment: None,
                })
            } else if live.query_database_owner.is_none()
                && live.connection.as_deref() == Some(target.connection_id.as_str())
                && live.database.as_deref() == Some(target.database.as_str())
            {
                // No picker scope: use exactly the original attached handle;
                // never reroute to another database or construct a default.
                None
            } else {
                return false;
            };
            let admission = QueuedSqlAdmission::ExactAsk {
                owner: snapshot,
                default_database,
            };
            (scope, admission)
        };
        self.enqueue_query(generation, sql, None, script, scope, admission)
    }

    fn supports_native_explain(&self) -> bool {
        self.session
            .lock()
            .is_ok_and(|session| session.supports_query_explain())
    }

    fn begin_native_explain(
        &mut self,
        generation: u32,
        sql: String,
        target: Option<datazen_ui_api::NativeQueryDatabase>,
    ) -> bool {
        if !self.supports_native_explain() {
            return false;
        }
        let session = {
            let Ok(live) = self.session.lock() else {
                return false;
            };
            if target
                .as_ref()
                .is_some_and(|target| !live.allows_query_database(target))
            {
                return false;
            }
            QueuedSqlAdmission::ExactSql(QueuedSqlAdmission::snapshot(&live))
        };
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let job = HostJob::ExplainQuery {
            generation,
            session,
            sql,
            stop: Arc::clone(&stop),
            target,
        };
        let sent = self.send_job(job);
        if sent {
            self.query_stops.insert(generation, stop);
        }
        sent
    }

    fn request_native_query_stop(&mut self, generation: u32) -> bool {
        let Some(stop) = self.query_stops.get(&generation) else {
            return false;
        };
        stop.store(true, std::sync::atomic::Ordering::Release);
        true
    }

    fn confirm_dangerous_execution(&self) -> Option<bool> {
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(
            &self.data_dir,
        ))
        .read_confirm_dangerous_execution()
    }
}
