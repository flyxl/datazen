use super::*;

pub trait QueryPort {
    desktop_fallback! {
        false;
        fn supports_native_query_stop(&self) -> bool;
        fn supports_catalog_query_database_selection(&self) -> bool;
        fn supports_native_query_transactions(&self) -> bool;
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
        fn supports_native_query_regex(&self) -> bool;
    }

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
        fn native_query_database_context(&self) -> Option<QueryDatabaseContext>;
        fn native_editor_profile(&self, _engine: &str) -> Option<native_navigator_objects::EditorProfile<'_>>;
        fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase>;
        fn rollback_native_query_for_switch(
            &mut self,
            _tab: u32,
            _source: &NativeQueryDatabase,
            _database: &str,
        ) -> Option<std::sync::mpsc::Receiver<bool>>;
        fn rollback_native_query_transaction(
            &mut self,
            _tab: u32,
            _source: &NativeQueryDatabase,
        ) -> Option<std::sync::mpsc::Receiver<bool>>;
        fn editor_statement_ranges(
            &self,
            _sql: &str,
        ) -> Option<Result<Vec<std::ops::Range<usize>>, String>>;
        fn poll_native_query_regex(&mut self) -> Option<native_query_regex::Delivery>;
        fn poll_native_regex_marks(&mut self) -> Option<native_query_regex::MarkDelivery>;
        fn native_sql_format_context(&self) -> Option<native_sql_format::NativeSqlFormatContext>;
        fn poll_native_sql_format(&mut self) -> Option<native_sql_format::NativeSqlFormatDelivery>;
        fn native_query_tool_target(&self) -> Option<NativeQueryToolTarget>;
        fn begin_native_query_tool_read(
            &mut self,
            _request: native_query_tool_metadata::ReadRequest,
        ) -> Option<native_query_tool_metadata::ReadReceiver>;
        fn confirm_dangerous_execution(&self) -> Option<bool>;
    }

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

    fn begin_native_sql_format(
        &mut self,
        _request: native_sql_format::NativeSqlFormatRequest,
    ) -> Result<(), native_sql_format::NativeSqlFormatError> {
        Err(native_sql_format::NativeSqlFormatError::Unavailable)
    }

    fn cancel_native_sql_format(&mut self, _generation: u64) {}
}
