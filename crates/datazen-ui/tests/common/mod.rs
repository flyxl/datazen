use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DatabaseNode, DesktopAdapter, SchemaNode, TablePage, DESKTOP_NOT_IMPLEMENTED,
};
use std::cell::RefCell;
use std::rc::Rc;

/// A host adapter that owns snippet storage (T3).
#[derive(Default)]
pub(crate) struct SnippetHostAdapter {
    pub snippets: Vec<datazen_ui_api::Snippet>,
    pub fail_next_save: bool,
}

datazen_ui_api::default_desktop_ports!(SnippetHostAdapter, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for SnippetHostAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for SnippetHostAdapter {
    fn snippets(&self) -> Result<Vec<datazen_ui_api::Snippet>, String> {
        Ok(self.snippets.clone())
    }

    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        if std::mem::take(&mut self.fail_next_save) {
            return Err("temporary snippet write failure".into());
        }
        self.snippets.push(datazen_ui_api::Snippet {
            name: name.to_owned(),
            sql: sql.to_owned(),
            metadata: None,
        });
        Ok(())
    }

    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        let snippet = self
            .snippets
            .iter_mut()
            .find(|snippet| snippet.name == name)
            .ok_or_else(|| format!("no snippet named {name}"))?;
        snippet.sql = sql.to_owned();
        Ok(())
    }

    fn delete_snippet(&mut self, name: &str) -> Result<(), String> {
        self.snippets.retain(|snippet| snippet.name != name);
        Ok(())
    }
}

impl datazen_ui_api::ports::TablePort for SnippetHostAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for SnippetHostAdapter {}

/// A host adapter that records export requests (T2) and owns their job snapshots.
pub(crate) struct PathAskingAdapter {
    pub exports: Rc<RefCell<Vec<(String, String, String, Option<String>)>>>,
}

impl PathAskingAdapter {
    pub fn new() -> (
        Self,
        Rc<RefCell<Vec<(String, String, String, Option<String>)>>>,
    ) {
        let exports = Rc::new(RefCell::new(Vec::new()));
        (
            Self {
                exports: Rc::clone(&exports),
            },
            exports,
        )
    }
}

datazen_ui_api::default_desktop_ports!(PathAskingAdapter, except ExportPort);

impl datazen_ui_api::ports::ConnectionPort for PathAskingAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::ExportPort for PathAskingAdapter {
    fn supports_settings_table_export(&self) -> bool {
        true
    }

    fn start_export(
        &mut self,
        table: &str,
        format: &str,
        range: &str,
        path: Option<&str>,
    ) -> Result<u64, String> {
        self.exports.borrow_mut().push((
            table.to_owned(),
            format.to_owned(),
            range.to_owned(),
            path.map(str::to_owned),
        ));
        Ok(7)
    }
}

impl datazen_ui_api::ports::TablePort for PathAskingAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for PathAskingAdapter {
    fn host_job_progress(&self, job: u64) -> Option<datazen_ui_api::ProgressSnapshot> {
        Some(datazen_ui_api::ProgressSnapshot {
            job,
            status: "running".into(),
            percent: 40,
            log: Vec::new(),
            backup_progress: None,
        })
    }
}

/// A host adapter that answers the inbound references (T5).
pub(crate) struct InboundAdapter;

datazen_ui_api::default_desktop_ports!(InboundAdapter, except SchemaPort);

impl datazen_ui_api::ports::ConnectionPort for InboundAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::SchemaPort for InboundAdapter {
    fn table_inbound_references(
        &self,
        table: &str,
    ) -> Result<Vec<datazen_ui_api::InboundRef>, String> {
        if table == "customers" {
            Ok(vec![datazen_ui_api::InboundRef {
                table: "orders".into(),
                column: "id".into(),
                referenced_column: "id".into(),
                constraint: "orders_customer_fk".into(),
            }])
        } else {
            Ok(Vec::new())
        }
    }
}

impl datazen_ui_api::ports::TablePort for InboundAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for InboundAdapter {}

/// A host adapter that owns the favorites store (T6).
pub(crate) struct FavoritesHostAdapter {
    pub favorites: Vec<datazen_ui_api::FavoriteSpec>,
}

datazen_ui_api::default_desktop_ports!(FavoritesHostAdapter, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for FavoritesHostAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for FavoritesHostAdapter {
    fn favorites(&self) -> Result<Vec<datazen_ui_api::FavoriteSpec>, String> {
        Ok(self.favorites.clone())
    }

    fn save_favorite(
        &mut self,
        connection: &str,
        title: &str,
        sql: &str,
    ) -> Result<String, String> {
        let id = format!("id-{}", self.favorites.len() + 1);
        self.favorites.push(datazen_ui_api::FavoriteSpec {
            id: id.clone(),
            connection: connection.to_owned(),
            title: title.to_owned(),
            sql: sql.to_owned(),
        });
        Ok(id)
    }

    fn rename_favorite(&mut self, id: &str, title: &str) -> Result<(), String> {
        let favorite = self
            .favorites
            .iter_mut()
            .find(|favorite| favorite.id == id)
            .ok_or_else(|| format!("no favorite {id}"))?;
        favorite.title = title.to_owned();
        Ok(())
    }

    fn delete_favorite(&mut self, id: &str) -> Result<(), String> {
        self.favorites.retain(|favorite| favorite.id != id);
        Ok(())
    }
}

impl datazen_ui_api::ports::TablePort for FavoritesHostAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for FavoritesHostAdapter {}

/// An adapter recording submissions from the mounted share dialog.
pub(crate) struct ImportHostAdapter {
    pub paths: Rc<RefCell<Vec<std::path::PathBuf>>>,
    pub reply: Option<datazen_ui_api::native_connection_import::Delivery>,
}

datazen_ui_api::default_desktop_ports!(ImportHostAdapter);

impl datazen_ui_api::ports::ConnectionPort for ImportHostAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }

    fn supports_native_connection_import(&self) -> bool {
        true
    }

    fn begin_native_connection_import(
        &mut self,
        request: datazen_ui_api::native_connection_import::Request,
    ) -> Result<(), datazen_ui_api::native_connection_import::Failure> {
        use datazen_ui_api::native_connection_import::{Delivery, Failure, Source};
        let Source::File(path) = request.source else {
            panic!("expected a file import");
        };
        self.paths.borrow_mut().push(path);
        let result = if request.password == "import-password" {
            Ok(datazen_ui_api::ConnectionImportResult {
                imported: 2,
                overwritten: 0,
                groups_added: 0,
                skipped: None,
            })
        } else {
            Err(Failure::WrongPassword)
        };
        self.reply = Some(Delivery {
            epoch: request.epoch,
            result,
        });
        Ok(())
    }

    fn poll_native_connection_import(
        &mut self,
    ) -> Option<datazen_ui_api::native_connection_import::Delivery> {
        self.reply.take()
    }
}

impl datazen_ui_api::ports::TablePort for ImportHostAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for ImportHostAdapter {}

/// N13: an adapter whose registry and dashboard answer.
#[derive(Default)]
pub(crate) struct AdapterServingWorkflows {
    pub saved_widget: Rc<RefCell<Option<(String, String)>>>,
    pub saved_workflow: Rc<RefCell<Option<(String, Vec<String>)>>>,
    pub ran: Rc<RefCell<Option<String>>>,
}

datazen_ui_api::default_desktop_ports!(AdapterServingWorkflows, except DashboardPort, DashboardEditorPort, WorkflowPort);

impl datazen_ui_api::ports::ConnectionPort for AdapterServingWorkflows {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::DashboardPort for AdapterServingWorkflows {
    fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        Ok(vec![DashboardWidget {
            id: 7,
            title: "Host Widget".into(),
            kind: "bar".into(),
        }])
    }

    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String> {
        if id != 7 {
            return Err(format!("no widget {id}"));
        }
        Ok(vec![(String::from("one"), 2), (String::from("two"), 5)])
    }
}

impl datazen_ui_api::ports::DashboardEditorPort for AdapterServingWorkflows {
    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String> {
        if title.trim().is_empty() {
            return Err("a widget needs a title".into());
        }
        *self.saved_widget.borrow_mut() = Some((title.to_owned(), query.to_owned()));
        Ok(7)
    }
}

impl datazen_ui_api::ports::TablePort for AdapterServingWorkflows {
    fn read_table_page(
        &mut self,
        _table: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::WorkflowPort for AdapterServingWorkflows {
    fn workflows(&self) -> Result<Vec<datazen_ui_api::Workflow>, String> {
        Ok(vec![datazen_ui_api::Workflow {
            name: "host-etl".into(),
            steps: vec!["SELECT count(*) FROM users".into()],
        }])
    }

    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String> {
        *self.saved_workflow.borrow_mut() = Some((name.to_owned(), steps.to_vec()));
        Ok(())
    }

    fn run_workflow(
        &mut self,
        name: &str,
    ) -> Result<Vec<datazen_ui_api::WorkflowStepResult>, String> {
        *self.ran.borrow_mut() = Some(name.to_owned());
        Ok(vec![datazen_ui_api::WorkflowStepResult {
            step: "SELECT count(*) FROM users".into(),
            ok: true,
            summary: "ok: 1 rows".into(),
        }])
    }
}

impl DesktopAdapter for AdapterServingWorkflows {}

/// An adapter whose read use case serves one distinctive row.
pub(crate) struct AdapterServingOneRow;

datazen_ui_api::default_desktop_ports!(AdapterServingOneRow);

impl datazen_ui_api::ports::ConnectionPort for AdapterServingOneRow {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::TablePort for AdapterServingOneRow {
    fn read_table_page(
        &mut self,
        table: &str,
        page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Ok(TablePage {
            table: table.into(),
            columns: vec![String::from("adapter")],
            rows: vec![vec![String::from("from-adapter")]],
            page,
            page_size: 1,
            total_rows: 1,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: None,
        })
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for AdapterServingOneRow {}

/// An adapter that serves a writable page but rejects every commit.
pub(crate) struct AdapterFailingCommits;

datazen_ui_api::default_desktop_ports!(AdapterFailingCommits);

impl datazen_ui_api::ports::ConnectionPort for AdapterFailingCommits {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::TablePort for AdapterFailingCommits {
    fn read_table_page(
        &mut self,
        table: &str,
        page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Ok(TablePage {
            table: table.into(),
            columns: vec![String::from("id"), String::from("name")],
            rows: vec![
                vec![String::from("0"), String::from("customer-0")],
                vec![String::from("1"), String::from("customer-1")],
            ],
            page,
            page_size: 2,
            total_rows: 2,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: None,
        })
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err("the desktop rejected the commit".into())
    }
}

impl DesktopAdapter for AdapterFailingCommits {}

/// Relational test host that delivers its supported jobs on every second poll.
pub(crate) struct JobAdapter {
    pub catalog: Option<Catalog>,
    pending: Vec<AdapterDelivery>,
    pub polls: u32,
    pub fail_commit: bool,
    pub fail_open: bool,
}

impl JobAdapter {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            polls: 0,
            catalog: None,
            fail_commit: false,
            fail_open: false,
        }
    }

    pub fn failing_commit() -> Self {
        Self {
            fail_commit: true,
            ..Self::new()
        }
    }

    pub fn failing_open() -> Self {
        Self {
            fail_open: true,
            ..Self::new()
        }
    }
}

datazen_ui_api::default_desktop_ports!(JobAdapter);

impl datazen_ui_api::ports::ConnectionPort for JobAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for JobAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for JobAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        let delivery = match job {
            // This fixture serves database panels and their shared host jobs.
            // Decline jobs owned by other ports without queuing a delivery.
            AdapterJob::NativeMcpClient { .. }
            | AdapterJob::ReadNativeDataSyncJobs
            | AdapterJob::RefreshQueryCompletion { .. }
            | AdapterJob::TableTransaction { .. }
            | AdapterJob::ReadColumnStats { .. }
            | AdapterJob::RefreshNativeDashboardSql { .. }
            | AdapterJob::PreviewTableRead { .. }
            | AdapterJob::RecoverNativeSyncHistory { .. }
            | AdapterJob::NativeDataSync { .. }
            | AdapterJob::SaveNativeSchemaConfig { .. }
            | AdapterJob::ReadNativeSchemaObjects { .. }
            | AdapterJob::CompareNativeUnifiedSchemaTable { .. }
            | AdapterJob::PrepareNativeUnifiedSchemaPlan { .. }
            | AdapterJob::DeployNativeUnifiedSchemaPlan { .. }
            | AdapterJob::PrepareNativeSchemaPlan { .. }
            | AdapterJob::DeployNativeSchemaPlan { .. }
            | AdapterJob::NativeDatabaseTransfer { .. }
            | AdapterJob::ReviewNativeTransferSqlFile { .. }
            | AdapterJob::RunNativeTransferSqlFile { .. }
            | AdapterJob::NativeMigrationProfiles { .. }
            | AdapterJob::RunNativeLegacyDashboardReport(_)
            | AdapterJob::RefreshNativeDashboardQuery(_)
            | AdapterJob::NativePrompts { .. }
            | AdapterJob::ReadFileSchemaCatalog { .. }
            | AdapterJob::ReadNamedFileTransferTable { .. }
            | AdapterJob::ReadNativeTransfer { .. }
            | AdapterJob::ReadNativeMigrationHistory { .. }
            | AdapterJob::ReviewNativeTransfer { .. }
            | AdapterJob::ReviewNativeCsv { .. }
            | AdapterJob::AppendNativeCsv { .. }
            | AdapterJob::PreviewNativeSync { .. }
            | AdapterJob::CompareNativeSchema { .. }
            | AdapterJob::RunNativeTransfer { .. }
            | AdapterJob::RunNativeWorkflowById { .. }
            | AdapterJob::ReadQueryHistory { .. }
            | AdapterJob::SearchToolbarQueryHistory { .. }
            | AdapterJob::ReadToolbarFavorites { .. }
            | AdapterJob::ReviewToolbarHistoryClear { .. }
            | AdapterJob::ConfirmToolbarHistoryClear { .. }
            | AdapterJob::CancelToolbarHistoryClear { .. }
            | AdapterJob::ReadGlobalQueryHistory { .. }
            | AdapterJob::DeleteHistoryRow { .. }
            | AdapterJob::SaveHistorySql { .. }
            | AdapterJob::SaveWorkflowCsv { .. }
            | AdapterJob::CommitNativeQueryEdits(_)
            | AdapterJob::ReleaseNativeQueryResult { .. }
            | AdapterJob::ProbeNativeTunnel { .. }
            | AdapterJob::SaveNativeChart { .. }
            | AdapterJob::SavePublishedQueryArtifact { .. }
            | AdapterJob::SaveNativeQueryExport { .. }
            | AdapterJob::ReadKv(_)
            | AdapterJob::CloseKv { .. } => return false,
            AdapterJob::RunWorkflow { generation, .. } => AdapterDelivery::WorkflowRun {
                generation,
                results: Ok(vec![datazen_ui_api::WorkflowStepResult {
                    step: "SELECT 1".into(),
                    ok: true,
                    summary: "1 rows".into(),
                }]),
            },
            AdapterJob::ValueSearch { generation, .. } => AdapterDelivery::ValueSearched {
                generation,
                hits: Ok(vec![
                    datazen_ui_api::ValueSearchHit {
                        table: "events".into(),
                        column: "label".into(),
                        matches: 2,
                    },
                    datazen_ui_api::ValueSearchHit {
                        table: "users".into(),
                        column: "name".into(),
                        matches: 1,
                    },
                ]),
            },
            AdapterJob::OpenConnection { generation, id } => AdapterDelivery::ConnectionOpened {
                generation,
                id: id.clone(),
                catalog: if self.fail_open {
                    Err(format!("cannot open '{id}'"))
                } else if let Some(catalog) = &self.catalog {
                    Ok(catalog.clone())
                } else {
                    Ok(Catalog {
                        databases: vec![DatabaseNode {
                            name: "main".into(),
                            schemas: vec![SchemaNode {
                                name: "main".into(),
                                tables: vec!["events".into(), "users".into()],
                                views: Vec::new(),
                            }],
                        }],
                    })
                },
            },
            AdapterJob::ReadTable {
                generation,
                table,
                page,
                page_size,
                ..
            } => AdapterDelivery::TablePage {
                generation,
                page: Ok(TablePage {
                    table,
                    columns: vec!["job".into()],
                    rows: vec![vec![format!("read-{generation}")]],
                    page,
                    page_size,
                    total_rows: 1,
                    sort: None,
                    filter: None,
                    primary_key: Vec::new(),
                    read_only: None,
                }),
            },
            AdapterJob::ReadBoundStructure { .. }
            | AdapterJob::ReadBoundTable { .. }
            | AdapterJob::ReadQueryCompletionColumns { .. } => return false,
            AdapterJob::ReadStructure { generation, table } => {
                let ddl = format!("CREATE TABLE {table} (job text);");
                AdapterDelivery::StructureRead {
                    generation,
                    table,
                    structure: Ok(datazen_ui_api::TableStructure {
                        ddl,
                        columns: vec![datazen_ui_api::ColumnSpec {
                            name: "job".into(),
                            sql_type: "text".into(),
                            nullable: true,
                        }],
                        primary_keys: Vec::new(),
                        indexes: vec![datazen_ui_api::IndexSpec {
                            name: "idx_job".into(),
                            columns: vec!["job".into()],
                            unique: true,
                            index_type: None,
                            primary: None,
                        }],
                        foreign_keys: Vec::new(),
                        ..Default::default()
                    }),
                }
            }
            AdapterJob::WidgetBars { generation, id } => AdapterDelivery::WidgetBarsRead {
                generation,
                id,
                bars: Ok(vec![("mon".into(), 1)]),
            },
            AdapterJob::InboundRefs { generation, table } => AdapterDelivery::InboundRefsRead {
                generation,
                table,
                refs: Ok(vec![datazen_ui_api::InboundRef {
                    table: "orders".into(),
                    column: "user_id".into(),
                    referenced_column: "id".into(),
                    constraint: "fk".into(),
                }]),
            },
            AdapterJob::CommitCells { generation, .. } => AdapterDelivery::CommitCount {
                generation,
                count: if self.fail_commit {
                    Err("rejected by the host".into())
                } else {
                    Ok(1)
                },
            },
            AdapterJob::PreviewCells { nonce, .. } => AdapterDelivery::CellPreviewRead {
                nonce,
                result: Err("edit preview not enabled in this test adapter".into()),
            },
            AdapterJob::CommitReviewedCells { generation, .. } => AdapterDelivery::CommitCount {
                generation,
                count: Err("reviewed commit not enabled in this test adapter".into()),
            },
            AdapterJob::RunQuery { generation, .. } => AdapterDelivery::QueryPage {
                generation,
                execution_stats: None,
                artifact: None,
                published: None,
                native_block_reason: None,
                page: Ok(TablePage {
                    table: "result".into(),
                    columns: vec!["job".into()],
                    rows: vec![vec![format!("query-{generation}")]],
                    page: 0,
                    page_size: 1,
                    total_rows: 1,
                    sort: None,
                    filter: None,
                    primary_key: Vec::new(),
                    read_only: None,
                }
                .into()),
            },
        };
        self.pending.push(delivery);
        true
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        self.polls += 1;
        if self.polls < 2 {
            return Vec::new();
        }
        self.polls = 0;
        std::mem::take(&mut self.pending)
    }
}

/// E1: host that panics on synchronous structure reads.
pub(crate) struct StructureStrictHost {
    pub accepted: Vec<AdapterJob>,
}

impl StructureStrictHost {
    pub fn new() -> Self {
        Self {
            accepted: Vec::new(),
        }
    }
}

datazen_ui_api::default_desktop_ports!(StructureStrictHost, except SchemaPort);

impl datazen_ui_api::ports::ConnectionPort for StructureStrictHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::SchemaPort for StructureStrictHost {
    fn table_ddl(&self, _: &str) -> Result<String, String> {
        panic!("the DDL read reached the adapter's synchronous path")
    }

    fn table_columns(&self, _: &str) -> Result<Vec<datazen_ui_api::ColumnSpec>, String> {
        panic!("the columns read reached the adapter's synchronous path")
    }

    fn table_indexes(&self, _: &str) -> Result<Vec<datazen_ui_api::IndexSpec>, String> {
        panic!("the indexes read reached the adapter's synchronous path")
    }

    fn table_foreign_keys(&self, _: &str) -> Result<Vec<datazen_ui_api::ForeignKeySpec>, String> {
        panic!("the foreign keys read reached the adapter's synchronous path")
    }
}

impl datazen_ui_api::ports::TablePort for StructureStrictHost {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for StructureStrictHost {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        self.accepted.push(job);
        true
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        self.accepted
            .drain(..)
            .map(|job| match job {
                AdapterJob::ReadStructure { generation, table } => {
                    let ddl = format!("CREATE TABLE {table} (id integer);");
                    AdapterDelivery::StructureRead {
                        generation,
                        table,
                        structure: Ok(datazen_ui_api::TableStructure {
                            ddl,
                            columns: vec![datazen_ui_api::ColumnSpec {
                                name: "id".into(),
                                sql_type: "integer".into(),
                                nullable: false,
                            }],
                            primary_keys: Vec::new(),
                            indexes: Vec::new(),
                            foreign_keys: Vec::new(),
                            ..Default::default()
                        }),
                    }
                }
                AdapterJob::ReadTable {
                    generation,
                    table,
                    page,
                    page_size,
                    ..
                } => AdapterDelivery::TablePage {
                    generation,
                    page: Ok(TablePage {
                        table,
                        columns: vec!["id".into()],
                        rows: vec![vec!["row".into()]],
                        page,
                        page_size,
                        total_rows: 1,
                        sort: None,
                        filter: None,
                        primary_key: Vec::new(),
                        read_only: None,
                    }),
                },
                _ => unreachable!("the test only sends structure and read jobs"),
            })
            .collect()
    }
}

/// E2: host with one widget that takes bars jobs.
pub(crate) struct DashboardsJobHost {
    pub accepted: Vec<AdapterJob>,
    pub polls: u32,
}

impl DashboardsJobHost {
    pub fn new() -> Self {
        Self {
            accepted: Vec::new(),
            polls: 0,
        }
    }
}

datazen_ui_api::default_desktop_ports!(DashboardsJobHost, except DashboardPort);

impl datazen_ui_api::ports::ConnectionPort for DashboardsJobHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::DashboardPort for DashboardsJobHost {
    fn dashboard_widgets(&self) -> Result<Vec<DashboardWidget>, String> {
        Ok(vec![DashboardWidget {
            id: 7,
            title: "Counts".into(),
            kind: "bar".into(),
        }])
    }

    fn widget_bars(&self, _: u64) -> Result<Vec<(String, u32)>, String> {
        panic!("the bars read reached the adapter's synchronous path")
    }
}

impl datazen_ui_api::ports::TablePort for DashboardsJobHost {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl DesktopAdapter for DashboardsJobHost {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        self.accepted.push(job);
        true
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        self.polls += 1;
        if self.polls < 2 {
            return Vec::new();
        }
        self.polls = 0;
        self.accepted
            .drain(..)
            .map(|job| match job {
                AdapterJob::WidgetBars { generation, id } => AdapterDelivery::WidgetBarsRead {
                    generation,
                    id,
                    bars: Ok(vec![("mon".into(), 3)]),
                },
                _ => unreachable!("the test only sends bars jobs"),
            })
            .collect()
    }
}

#[allow(dead_code)]
pub fn glyph_ids(system: &mut rune::text::TextSystem, text: &str) -> Vec<u32> {
    use rune::text::engine::PositionedItem;
    let layout = system.layout_rich(text, &[], datazen_ui::type_::LABEL, 2.0, None);
    let mut ids = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedItem::GlyphRun(run) = item {
                ids.extend(run.glyphs().map(|g| g.id));
            }
        }
    }
    ids
}
