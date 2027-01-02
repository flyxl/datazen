use super::*;

pub trait SchemaPort {
    desktop_fallback! {
        false;
        fn supports_native_admin_create(
            &self,
            _target: &NativeQueryToolTarget,
            _command: &str,
        ) -> bool;
        fn supports_native_drop_database(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
        ) -> bool;
        fn supports_native_close_database(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
        ) -> bool;
        fn supports_native_drop_schema(
            &self,
            _target: &NativeQueryToolTarget,
            _database: &str,
            _schema: &str,
        ) -> bool;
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
        fn submit_native_drop_database(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        fn submit_native_close_database(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<bool, String>>, String>;
        fn submit_native_drop_schema(
            &mut self,
            _target: NativeQueryToolTarget,
            _database: String,
            _schema: String,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
        fn submit_native_drop_relation(
            &mut self,
            _target: NativeStructureTarget,
            _kind: NativeRelationKind,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String>;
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
        fn save_native_er_export(
            &mut self,
            _attachment: &native_navigator_objects::Attachment,
            _format: NativeErExportFormat,
            _destination: &std::path::Path,
            _bytes: &[u8],
        ) -> Result<(), String>;
        fn table_ddl(&self, _table: &str) -> Result<String, String>;
        fn table_columns(&self, _table: &str) -> Result<Vec<ColumnSpec>, String>;
        fn table_indexes(&self, _table: &str) -> Result<Vec<IndexSpec>, String>;
        fn table_foreign_keys(&self, _table: &str) -> Result<Vec<ForeignKeySpec>, String>;
        fn table_inbound_references(&self, _table: &str) -> Result<Vec<InboundRef>, String>;
    }

    desktop_fallback! {
        None;
        fn native_drop_relation_kind(
            &self,
            _target: &NativeStructureTarget,
        ) -> Option<NativeRelationKind>;
        fn native_er_table_target(
            &self,
            _attachment: &native_navigator_objects::Attachment,
            _database: &str,
            _display_schema: &str,
            _relation: &native_er_catalog::Identity,
        ) -> Option<NativeStructureTarget>;
    }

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
