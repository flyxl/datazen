use super::*;

pub trait QueryPort {
    desktop_fallback! {
        false;
        fn supports_native_query_stop(&self) -> bool;
        /// The adapter can open a separate editor session for a database in the workspace catalog.
        fn supports_catalog_query_database_selection(&self) -> bool;
        /// Whether editor queries share a persistent host session that can pin
        /// explicit transaction control to one query tab.
        fn supports_native_query_transactions(&self) -> bool;
        /// Supported native SQL drivers can explicitly run a bounded script of SELECT statements.
        fn supports_native_query_script(&self) -> bool;
        fn begin_native_query_script(&mut self, _generation: u32, _sql: String) -> bool;
        fn begin_native_query_at(
            &mut self,
            _generation: u32,
            _sql: String,
            _target: NativeQueryDatabase,
            _script: bool,
        ) -> bool;
        fn native_query_transaction_open(&self, _tab: u32, _source: &NativeQueryDatabase) -> bool;
        /// Submit ordinary Run's Ask decision only for its originally captured
        /// live attachment and physical database. Unavailable adapters refuse.
        fn begin_native_query_ask(
            &mut self,
            _generation: u32,
            _sql: String,
            _target: NativeQueryDatabase,
            _attachment: native_navigator_objects::Attachment,
            _script: bool,
        ) -> bool;
        fn supports_native_explain(&self) -> bool;
        fn begin_native_explain(
            &mut self,
            _generation: u32,
            _sql: String,
            _target: Option<NativeQueryDatabase>,
        ) -> bool;
        fn request_native_query_stop(&mut self, _generation: u32) -> bool;
        /// The optional local, isolated Native Find worker; never an in-process fallback.
        fn supports_native_query_regex(&self) -> bool;
    }

    /// Run a script while keeping a redacted SQL snapshot for persistent
    /// history when a bind value contains a credential-like parameter.
    fn begin_native_query_script_with_history(
        &mut self,
        generation: u32,
        sql: String,
        _history_sql: Option<String>,
    ) -> bool {
        self.begin_native_query_script(generation, sql)
    }

    desktop_fallback! {
        None;
        /// PostgreSQL profiles with no saved database may choose a catalogued database per editor.
        fn native_query_database_context(&self) -> Option<QueryDatabaseContext>;
        /// Read-only registry metadata, independent of the active worksheet.
        fn native_editor_profile(&self, _engine: &str) -> Option<native_navigator_objects::EditorProfile<'_>>;
        /// Exact current SQL catalog route, including profiles without a database picker.
        fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase>;
        fn rollback_native_query_for_switch(
            &mut self,
            _tab: u32,
            _source: &NativeQueryDatabase,
            _database: &str,
        ) -> Option<std::sync::mpsc::Receiver<bool>>;
        /// Roll back the transaction pinned to one exact Query tab after the
        /// driver reports that the transaction is aborted.
        fn rollback_native_query_transaction(
            &mut self,
            _tab: u32,
            _source: &NativeQueryDatabase,
        ) -> Option<std::sync::mpsc::Receiver<bool>>;
        /// Dialect-exact statement ranges for the active editor connection. Native
        /// adapters may delegate to the linked engine's non-executing parser.
        fn editor_statement_ranges(
            &self,
            _sql: &str,
        ) -> Option<Result<Vec<std::ops::Range<usize>>, String>>;
        fn poll_native_query_regex(&mut self) -> Option<native_query_regex::Delivery>;
        fn poll_native_regex_marks(&mut self) -> Option<native_query_regex::MarkDelivery>;
        /// Exact live SQL session/configuration only when the local formatter
        /// has been installed. Default adapters do not claim a formatter.
        fn native_sql_format_context(&self) -> Option<native_sql_format::NativeSqlFormatContext>;
        /// Nonblocking, with no raw engine diagnostics or SQL in errors.
        fn poll_native_sql_format(&mut self) -> Option<native_sql_format::NativeSqlFormatDelivery>;
        /// Safe active SQL connection metadata for an optional native query tool.
        /// An unwired adapter or session with no known database returns None.
        fn native_query_tool_target(&self) -> Option<NativeQueryToolTarget>;
        /// Queue a qualified read. No IO runs on the frame thread; the receiver
        /// is polled without blocking. Unwired backends simply return None.
        fn begin_native_query_tool_read(
            &mut self,
            _request: native_query_tool_metadata::ReadRequest,
        ) -> Option<native_query_tool_metadata::ReadReceiver>;
        /// Authoritative saved dangerous-SQL confirmation preference, if available.
        /// Only Some(false) is an explicit opt-out; None must not suppress review.
        fn confirm_dangerous_execution(&self) -> Option<bool>;
    }

    /// Execute for a specific query tab so open transactions cannot cross tabs.
    fn begin_owned_native_query(
        &mut self,
        _tab: u32,
        generation: u32,
        sql: String,
        target: NativeQueryDatabase,
        attachment: Option<native_navigator_objects::Attachment>,
        script: bool,
    ) -> bool {
        match attachment {
            Some(attachment) => {
                self.begin_native_query_ask(generation, sql, target, attachment, script)
            }
            None => self.begin_native_query_at(generation, sql, target, script),
        }
    }

    /// Execute a query with an optional SQL snapshot used only for persistent
    /// history. Hosts that persist history should override this to avoid
    /// recording sensitive bind values from the execution SQL.
    fn begin_owned_native_query_with_history(
        &mut self,
        tab: u32,
        generation: u32,
        sql: String,
        target: NativeQueryDatabase,
        attachment: Option<native_navigator_objects::Attachment>,
        script: bool,
        _history_sql: Option<String>,
    ) -> bool {
        self.begin_owned_native_query(tab, generation, sql, target, attachment, script)
    }

    /// Release any query session/transaction retained for a closed editor tab.
    fn retire_native_query_transaction(&mut self, _tab: u32) {}

    desktop_fallback! {
        Err(native_query_regex::Error::Unavailable);
        fn begin_native_query_regex(
            &mut self,
            _request: native_query_regex::Request,
        ) -> Result<(), native_query_regex::Error>;
        fn begin_native_regex_marks(
            &mut self,
            _request: native_query_regex::MarkRequest,
        ) -> Result<(), native_query_regex::Error>;
    }

    fn cancel_native_query_regex(&mut self, _id: u64) {}

    fn cancel_native_regex_marks(&mut self, _id: u64) {}

    /// Enqueue bounded local-only work off the UI thread. Err means no
    /// job was accepted and no answer for that generation will follow.
    fn begin_native_sql_format(
        &mut self,
        _request: native_sql_format::NativeSqlFormatRequest,
    ) -> Result<(), native_sql_format::NativeSqlFormatError> {
        Err(native_sql_format::NativeSqlFormatError::Unavailable)
    }

    /// Stop/invalidate a superseded job. A racing completion may still
    /// reach poll, and the UI independently rejects its generation.
    fn cancel_native_sql_format(&mut self, _generation: u64) {}
}
