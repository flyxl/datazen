use super::*;

pub trait SchemaPort {
    desktop_fallback! {
        false;
        /// Whether the exact live SQL target offers one of the Native admin-create
        /// commands. This is a menu hint only; both worker requests revalidate the
        /// owner and driver capability.
        fn supports_native_admin_create(
            &self,
            _target: &NativeQueryToolTarget,
            _command: &str,
        ) -> bool;
        /// Whether the exact live SQL target exposes the destructive database
        /// command for the selected catalog database. This is a menu hint only;
        /// submission revalidates the target and driver command definition.
        fn supports_native_drop_database(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
        ) -> bool;
        /// Whether the exact live SQL connection can run the React-equivalent
        /// per-database resource close action. This only releases driver-owned
        /// database resources; it never closes the connection itself.
        fn supports_native_close_database(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
        ) -> bool;
        /// Whether the exact live SQL target exposes a destructive schema command
        /// for the selected schema inside a catalog database.
        fn supports_native_drop_schema(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
            _schema: &str,
        ) -> bool;
        /// Whether the exact live SQL table can be truncated. This is only a menu
        /// hint; submission revalidates the session, relation kind, and write access.
        fn native_truncate_table_available(&self, _target: &NativeStructureTarget) -> bool;
        fn supports_native_index_change(&self, _target: &NativeStructureTarget) -> bool;
        fn supports_native_er_export(&self) -> bool;
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn begin_native_admin_create(
            &mut self,
            _target: NativeQueryToolTarget,
            _command: String,
        ) -> Result<native_admin_create::DefinitionReply, String>;
        fn submit_native_admin_create(
            &mut self,
            _target: NativeQueryToolTarget,
            _command: String,
            _input: Vec<(String, String)>,
        ) -> Result<native_admin_create::ExecuteReply, String>;
        /// Submit the confirmed database drop without blocking the UI frame loop.
        fn submit_native_drop_database(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        /// Close driver-owned resources for one catalog database without closing
        /// the shared live session. `Ok(false)` means the driver had nothing to
        /// release, which is a normal outcome.
        fn submit_native_close_database(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<bool, String>>, String>;
        /// Submit the confirmed schema drop without blocking the UI frame loop.
        fn submit_native_drop_schema(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
            _schema: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        /// Submit the confirmed relation drop without blocking the UI frame loop.
        fn submit_native_drop_relation(
            &mut self,
            _target: NativeStructureTarget,
            _kind: NativeRelationKind,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        /// Submit the confirmed table truncation without blocking the UI frame loop.
        fn submit_native_truncate_table(
            &mut self,
            _target: NativeStructureTarget,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        fn submit_native_create_table(
            &mut self,
            _request: native_create_table::Request,
            _reviewed: native_create_table::Preview,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        fn begin_native_create_table(
            &mut self,
            _target: NativeQueryToolTarget,
        ) -> Result<native_create_table::SetupReply, String>;
        fn preview_native_create_table(
            &mut self,
            _request: native_create_table::Request,
        ) -> Result<native_create_table::Reply, String>;
        /// Read the real driver capability/plan for a provisional create draft.
        /// This never executes SQL. The returned exact review is required to submit.
        fn review_native_index(
            &mut self,
            _target: NativeStructureTarget,
            _change: Option<NativeIndexChange>,
        ) -> Result<NativeIndexReviewReply, String>;
        fn start_native_index_change(
            &mut self,
            _target: NativeStructureTarget,
            _change: NativeIndexChange,
            _reviewed: Option<NativeReviewedIndexPlan>,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        fn start_native_column_change(
            &mut self,
            _target: NativeStructureTarget,
            _changes: Vec<ColumnDraft>,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        /// The caller must recheck the mounted ER snapshot after a user-selected
        /// picker destination. Native rechecks the live attachment in the writer.
        fn save_native_er_export(
            &mut self,
            _attachment: &native_navigator_objects::Attachment,
            _format: NativeErExportFormat,
            _destination: &std::path::Path,
            _bytes: &[u8],
        ) -> Result<(), String>;
        /// The table's DDL from the host's catalog (N10). The default answers
        /// the fixed error; the UI falls back to the memory port.
        fn table_ddl(&self, _table: &str) -> Result<String, String>;
        /// The table's columns from the host's catalog (N10).
        fn table_columns(&self, _table: &str) -> Result<Vec<ColumnSpec>, String>;
        /// The table's indexes from the host's catalog (N10).
        fn table_indexes(&self, _table: &str) -> Result<Vec<IndexSpec>, String>;
        /// The table's foreign keys from the host's catalog (N10).
        fn table_foreign_keys(&self, _table: &str) -> Result<Vec<ForeignKeySpec>, String>;
        /// The inbound references of one table (T5): the other tables' columns
        /// that reference it. The default answers the fixed error; the demo
        /// process has no scan and the UI refuses honestly.
        fn table_inbound_references(&self, _table: &str) -> Result<Vec<InboundRef>, String>;
    }

    desktop_fallback! {
        None;
        /// Return the exact writable relation kind from the current live catalog.
        /// This is a menu hint only; submission revalidates session and relation.
        fn native_drop_relation_kind(
            &self,
            _target: &NativeStructureTarget,
        ) -> Option<NativeRelationKind>;
        /// Resolve a mounted ER node to an exact table that supports read-only bound views.
        fn native_er_table_target(
            &self,
            _attachment: &native_navigator_objects::Attachment,
            _database: &str,
            _display_schema: &str,
            _relation: &native_er_catalog::Identity,
        ) -> Option<NativeStructureTarget>;
    }

    /// Project a view's exact ER relation targets together. Results retain input
    /// order and length; a missing item is not permission to use its neighbors.
    /// Older adapters overriding the single-row contract remain compatible.
    fn native_er_table_targets(
        &self,
        attachment: &native_navigator_objects::Attachment,
        database: &str,
        display_schema: &str,
        relations: &[&native_er_catalog::Identity],
    ) -> Option<Vec<Option<NativeStructureTarget>>> {
        Some(
            relations
                .iter()
                .map(|relation| {
                    self.native_er_table_target(attachment, database, display_schema, relation)
                })
                .collect(),
        )
    }

    fn begin_native_er_catalog(
        &mut self,
        _request: native_er_catalog::Request,
    ) -> Result<native_er_catalog::Pending, native_er_catalog::Error> {
        Err(native_er_catalog::Error::Unsupported)
    }
}
