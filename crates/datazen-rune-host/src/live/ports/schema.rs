use super::*;
use datazen_ui_api::ports::ConnectionPort;

impl datazen_ui_api::ports::SchemaPort for LiveAdapter {
    fn supports_native_admin_create(
        &self,
        target: &datazen_ui_api::NativeQueryToolTarget,
        command: &str,
    ) -> bool {
        native_admin_create::available(&self.session, target, command)
    }

    fn begin_native_admin_create(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
        command: String,
    ) -> Result<datazen_ui_api::native_admin_create::DefinitionReply, String> {
        if !self.supports_native_admin_create(&target, &command) {
            return Err(native_admin_create::UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_admin_create::UNAVAILABLE,
            async move |live, admission| {
                native_admin_create::describe(live, admission, &target, &command).await
            },
        )
    }

    fn submit_native_admin_create(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
        command: String,
        input: Vec<(String, String)>,
    ) -> Result<datazen_ui_api::native_admin_create::ExecuteReply, String> {
        if !self.supports_native_admin_create(&target, &command) {
            return Err(native_admin_create::UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_admin_create::UNAVAILABLE,
            async move |live, admission| {
                native_admin_create::execute(live, admission, &target, &command, input).await
            },
        )
    }

    fn supports_native_drop_database(
        &self,
        target: &datazen_ui_api::NativeQueryToolTarget,
        database: &str,
    ) -> bool {
        DropObject::Database.available(&self.session, target, database)
    }

    fn submit_native_drop_database(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
        database: String,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        if !self.supports_native_drop_database(&target, &database) {
            return Err(native_drop::DATABASE_UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_drop::DATABASE_UNAVAILABLE,
            async move |live, admission| {
                DropObject::Database
                    .execute(live, admission, &target, &database)
                    .await
            },
        )
    }

    fn supports_native_close_database(
        &self,
        target: &datazen_ui_api::NativeQueryToolTarget,
        database: &str,
    ) -> bool {
        native_close_database::available(&self.session, target, database)
    }

    fn submit_native_close_database(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
        database: String,
    ) -> Result<std::sync::mpsc::Receiver<Result<bool, String>>, String> {
        if !self.supports_native_close_database(&target, &database) {
            return Err(native_close_database::UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_close_database::UNAVAILABLE,
            async move |live, admission| {
                native_close_database::execute(live, admission, &target, &database).await
            },
        )
    }

    fn supports_native_drop_schema(
        &self,
        target: &datazen_ui_api::NativeQueryToolTarget,
        database: &str,
        schema: &str,
    ) -> bool {
        DropObject::Schema(schema).available(&self.session, target, database)
    }

    fn submit_native_drop_schema(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
        database: String,
        schema: String,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        if !self.supports_native_drop_schema(&target, &database, &schema) {
            return Err(native_drop::SCHEMA_UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_drop::SCHEMA_UNAVAILABLE,
            async move |live, admission| {
                DropObject::Schema(&schema)
                    .execute(live, admission, &target, &database)
                    .await
            },
        )
    }

    fn native_drop_relation_kind(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> Option<datazen_ui_api::NativeRelationKind> {
        use datazen_ui_api::NativeRelationKind as Kind;
        let kind = {
            let session = self.session.lock().ok()?;
            let relation = session.table_targets.export_relation(
                &target.database,
                &datazen_ui_api::native_batch_export::Relation {
                    schema: target.schema.clone(),
                    name: target.table.clone(),
                },
            )?;
            if relation.is_system_table {
                return None;
            } else if relation.is_materialized_view {
                Kind::MaterializedView
            } else if relation.is_view {
                Kind::View
            } else {
                Kind::Table
            }
        };
        RelationAction::Drop(kind)
            .available(&self.session, target)
            .then_some(kind)
    }

    fn submit_native_drop_relation(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        kind: datazen_ui_api::NativeRelationKind,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        if self.native_drop_relation_kind(&target) != Some(kind) {
            return Err(native_relation::DROP_UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_relation::DROP_UNAVAILABLE,
            async move |live, admission| {
                RelationAction::Drop(kind)
                    .execute(live, admission, &target)
                    .await
            },
        )
    }

    fn native_truncate_table_available(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        RelationAction::Truncate.available(&self.session, target)
    }

    fn submit_native_truncate_table(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        if !self.native_truncate_table_available(&target) {
            return Err(native_relation::TRUNCATE_UNAVAILABLE.into());
        }
        self.enqueue_command(
            native_relation::TRUNCATE_UNAVAILABLE,
            async move |live, admission| {
                RelationAction::Truncate
                    .execute(live, admission, &target)
                    .await
            },
        )
    }

    fn begin_native_create_table(
        &mut self,
        target: datazen_ui_api::NativeQueryToolTarget,
    ) -> Result<datazen_ui_api::native_create_table::SetupReply, String> {
        self.enqueue_sql(sql_jobs::STRUCTURE_UNAVAILABLE, |session, reply| {
            HostJob::DescribeCreateTable {
                session,
                target,
                reply,
            }
        })
    }

    fn submit_native_create_table(
        &mut self,
        request: datazen_ui_api::native_create_table::Request,
        reviewed: datazen_ui_api::native_create_table::Preview,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        let revision = self
            .profiles
            .revision_of(&request.target.current.connection_id);
        self.enqueue_sql(sql_jobs::STRUCTURE_UNAVAILABLE, |session, reply| {
            HostJob::SubmitCreateTable {
                session,
                request,
                reviewed,
                revision,
                reply,
            }
        })
    }

    fn preview_native_create_table(
        &mut self,
        request: datazen_ui_api::native_create_table::Request,
    ) -> Result<datazen_ui_api::native_create_table::Reply, String> {
        self.enqueue_sql(sql_jobs::STRUCTURE_UNAVAILABLE, |session, reply| {
            HostJob::PreviewCreateTable {
                session,
                request,
                reply,
            }
        })
    }

    fn supports_native_index_change(&self, target: &datazen_ui_api::NativeStructureTarget) -> bool {
        self.session.lock().is_ok_and(|session| {
            !session.read_only
                && bound_structure::resolve(target, &session).is_some()
                && !bound_structure::is_view(target, &session)
                && session.driver.as_ref().is_some_and(|driver| {
                    datazen_driver_api::driver_supports_index_changes(&driver.driver_type())
                })
        })
    }

    fn start_native_index_change(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        change: datazen_ui_api::NativeIndexChange,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        let revision = self.profiles.revision_of(&target.connection);
        self.enqueue_sql("The index worker is unavailable.", |session, reply| {
            HostJob::ChangeStructure {
                session,
                target,
                revision,
                change: column_change::Change::Index(change),
                reply,
            }
        })
    }

    fn start_native_column_change(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        changes: Vec<datazen_ui_api::ColumnDraft>,
    ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
        let revision = self.profiles.revision_of(&target.connection);
        self.enqueue_sql(sql_jobs::STRUCTURE_UNAVAILABLE, |session, reply| {
            HostJob::ChangeStructure {
                session,
                target,
                revision,
                change: column_change::Change::Column(changes),
                reply,
            }
        })
    }

    fn begin_native_er_catalog(
        &mut self,
        request: datazen_ui_api::native_er_catalog::Request,
    ) -> Result<datazen_ui_api::native_er_catalog::Pending, datazen_ui_api::native_er_catalog::Error>
    {
        use datazen_ui_api::native_er_catalog::Error;
        if self.native_navigator_objects_attachment().as_ref() != Some(&request.attachment) {
            return Err(Error::Stale);
        }
        let (reply, receive) = std::sync::mpsc::channel();
        self.jobs
            .get_mut()
            .map_err(|_| Error::Unavailable)?
            .send(HostJob::ReadErCatalog {
                request,
                reply,
                queued_at: std::time::Instant::now(),
            })
            .map_err(|_| Error::Unavailable)?;
        Ok(receive)
    }

    fn native_er_table_target(
        &self,
        attachment: &datazen_ui_api::native_navigator_objects::Attachment,
        database: &str,
        display_schema: &str,
        relation: &datazen_ui_api::native_er_catalog::Identity,
    ) -> Option<datazen_ui_api::NativeStructureTarget> {
        self.native_er_table_targets(attachment, database, display_schema, &[relation])?
            .into_iter()
            .next()
            .flatten()
    }

    fn native_er_table_targets(
        &self,
        attachment: &datazen_ui_api::native_navigator_objects::Attachment,
        database: &str,
        display_schema: &str,
        relations: &[&datazen_ui_api::native_er_catalog::Identity],
    ) -> Option<Vec<Option<datazen_ui_api::NativeStructureTarget>>> {
        let live = self.session.lock().ok()?;
        er_catalog::table_targets(&live, attachment, database, display_schema, relations)
    }

    fn supports_native_er_export(&self) -> bool {
        true
    }

    fn save_native_er_export(
        &mut self,
        attachment: &datazen_ui_api::native_navigator_objects::Attachment,
        format: datazen_ui_api::NativeErExportFormat,
        destination: &std::path::Path,
        bytes: &[u8],
    ) -> Result<(), String> {
        const FAILED: &str = "Could not save the ER diagram.";
        if !format.allows_destination(destination) || !format.allows_bytes(bytes) {
            return Err(FAILED.into());
        }
        let session = self.session.lock().map_err(|_| FAILED.to_owned())?;
        if navigator_objects::attachment(&session).as_ref() != Some(attachment) {
            return Err(FAILED.into());
        }
        // Keep the attachment stable across the actual atomic no-clobber
        // commit. The caller is the same UI event that rechecked the graph.
        let saved = crate::jobs::save_new_bytes(destination, bytes).map_err(|_| FAILED.to_owned());
        drop(session);
        saved
    }

    fn table_ddl(&self, _table: &str) -> Result<String, String> {
        // E3: the DDL read runs as part of the structure job (E1) — a
        // remote DDL render is unbounded IO and never the frame loop's to
        // wait for. The DDL view renders the job's cached answer; this
        // synchronous path stays closed so no caller can block the loop
        // by accident.
        Err("the DDL read goes through the structure job — open the table and switch to the DDL view".into())
    }

    fn table_columns(&self, table: &str) -> Result<Vec<datazen_ui_api::ColumnSpec>, String> {
        let schema = self.cached(table)?;
        Ok(schema
            .columns
            .iter()
            .map(|column| datazen_ui_api::ColumnSpec {
                name: column.name.clone(),
                sql_type: column.data_type.clone(),
                nullable: column.nullable,
            })
            .collect())
    }

    fn table_indexes(&self, table: &str) -> Result<Vec<datazen_ui_api::IndexSpec>, String> {
        let schema = self.cached(table)?;
        Ok(schema.indexes.iter().map(index_spec).collect())
    }

    fn table_foreign_keys(
        &self,
        table: &str,
    ) -> Result<Vec<datazen_ui_api::ForeignKeySpec>, String> {
        let schema = self.cached(table)?;
        Ok(schema
            .foreign_keys
            .iter()
            .map(|key| datazen_ui_api::ForeignKeySpec {
                name: key.name.clone(),
                columns: key.columns.clone(),
                target_table: key.referenced_table.clone(),
                target_columns: key.referenced_columns.clone(),
            })
            .collect())
    }

    fn table_inbound_references(&self, _table: &str) -> Result<Vec<InboundRef>, String> {
        // E3: the inbound scan runs as a job over the live session — the
        // walk of the whole catalog is unbounded IO and never the frame
        // loop's to wait for. The references button sends the job and the
        // list renders its delivery; this synchronous path stays closed.
        Err("the inbound scan goes through the inbound job — the references button runs it".into())
    }
}
