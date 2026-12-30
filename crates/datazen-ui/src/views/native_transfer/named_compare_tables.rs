//! Literal table selection for the existing SQLite read-only comparisons.
use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{col, tok, El, ScrollSpec};

pub(super) fn mount(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let tool = state.native_transfer.tool;
    if tool == NativeTool::Transfer {
        return None;
    }
    let (epoch, catalog) = state
        .native_transfer
        .named_sqlite_catalog_lease(tool, side)?;
    if catalog.tables.is_empty() {
        return None;
    }
    let prefix = side.key();
    let mut options = col()
        .w_full()
        .max_h(96.0)
        .gap(2.0)
        .key(format!("native-compare-{prefix}-table-options"))
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for table in &catalog.tables {
        let selected = catalog.choice.table.as_ref() == Some(table);
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: catalog.choice.connection_id.clone(),
            table: Some(table.clone()),
        };
        let caption = if selected {
            format!("✓ {table}")
        } else {
            table.clone()
        };
        let identity = catalog.identity.clone();
        options = options.child(
            super::button(
                format!("native-compare-{prefix}-pick-table-{table}"),
                caption,
                theme,
                move |s| s.choose_named_sqlite_table(tool, side, epoch, &identity, choice.clone()),
            )
            .w_full(),
        );
    }
    Some(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_transfer::TransferCatalog, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile,
        DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct CatalogOnly(Rc<RefCell<Vec<AdapterJob>>>);

    datazen_ui_api::default_desktop_ports!(CatalogOnly, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for CatalogOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::TablePort for CatalogOnly {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("no row reads")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no writes")
        }
    }

    impl datazen_ui_api::ports::TransferPort for CatalogOnly {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::TEST_ENGINES
        }

        fn supports_native_transfer(&self) -> bool {
            true
        }
    }

    impl DesktopAdapter for CatalogOnly {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(
                matches!(
                    job,
                    AdapterJob::ReadNamedFileTransferTable { .. }
                        | AdapterJob::ReadFileSchemaCatalog { .. }
                ),
                "named choice must never fall back to a bare read or start an operation"
            );
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn mounted_tools(state: &AppState, _: &mut Cx<AppState>) -> El {
        crate::views::tools_sync::tools_page(
            state,
            crate::ui::theme::app_theme(false),
            false,
            &mut Vec::new(),
        )
    }

    fn choice(profile: &str, table: &str) -> TransferChoice {
        TransferChoice {
            requested_scope: None,
            connection_id: profile.into(),
            table: Some(table.into()),
        }
    }

    fn catalog(choice: TransferChoice, identity: &str, tables: &[&str]) -> TransferCatalog {
        TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice,
            identity: identity.into(),
            tables: tables.iter().map(|table| (*table).into()).collect(),
            columns: vec!["id".into()],
            column_types: Vec::new(),
            primary_keys: vec!["id".into()],
            read_only: true,
            sql_scope: None,
        }
    }

    #[test]
    fn mounted_readonly_tools_named_table_preserves_file_lease_and_refuses_stale_choice() {
        use TransferSide::Source;
        for tool in [NativeTool::SchemaDiff, NativeTool::SyncPreview] {
            let jobs = Rc::new(RefCell::new(Vec::new()));
            let mut state = AppState::default();
            state.desktop = Box::new(CatalogOnly(jobs.clone()));
            state.native_transfer.tool = tool;
            let requested = choice("source", "exact.table");
            let source = choice("source", "first");
            let source_catalog = catalog(source.clone(), "source-file", &["first", "exact.table"]);
            let target = choice("target", "existing");
            let target_catalog = catalog(target.clone(), "target-file", &["existing"]);

            state.native_transfer.source.active = Some(source);
            state.native_transfer.source.catalog = Some(source_catalog.clone());
            let old_epoch = state
                .native_transfer
                .named_sqlite_catalog_lease(tool, Source)
                .unwrap()
                .0;
            state.native_transfer.target.active = Some(target);
            state.native_transfer.target.catalog = Some(target_catalog.clone());

            state.set_native_tool(NativeTool::Transfer);
            state.set_native_tool(tool);
            let epoch = state
                .native_transfer
                .named_sqlite_catalog_lease(tool, Source)
                .unwrap()
                .0;
            assert_ne!(old_epoch, epoch);
            state.choose_named_sqlite_table(
                tool,
                Source,
                old_epoch,
                "source-file",
                requested.clone(),
            );
            state.choose_named_sqlite_table(
                tool,
                Source,
                epoch,
                "replaced-file",
                requested.clone(),
            );
            state.choose_named_sqlite_table(
                tool,
                Source,
                epoch,
                "source-file",
                choice("source", "absent"),
            );
            state.choose_named_sqlite_table(
                tool,
                Source,
                epoch,
                "source-file",
                choice("other", "exact.table"),
            );
            state.choose_named_sqlite_table(
                NativeTool::Transfer,
                Source,
                epoch,
                "source-file",
                requested.clone(),
            );
            assert!(
                jobs.borrow().is_empty(),
                "stale notices and invalid choices cannot start reads"
            );
            assert_eq!(
                state.native_transfer.source.catalog.as_ref(),
                Some(&source_catalog)
            );

            let mut rt = Runtime::new(state, mounted_tools, (900.0, 640.0), Env::new(false, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.0);
            assert!(jobs.borrow().is_empty(), "mounting the option must not act");
            let (x, y) = rt
                .find("native-compare-source-pick-table-exact.table")
                .expect("real Source option");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.settle_all();

            let dispatched = jobs.borrow();
            assert_eq!(dispatched.len(), 1);
            let send_epoch = match (&dispatched[0], tool) {
                (
                    AdapterJob::ReadFileSchemaCatalog {
                        epoch,
                        side: Source,
                        choice,
                        expected_file: Some(identity),
                    },
                    NativeTool::SchemaDiff,
                )
                | (
                    AdapterJob::ReadNamedFileTransferTable {
                        epoch,
                        side: Source,
                        choice,
                        expected_identity: identity,
                    },
                    NativeTool::SyncPreview,
                ) => {
                    assert_eq!(choice, &requested);
                    assert_eq!(identity, "source-file");
                    *epoch
                }
                _ => panic!("wrong exact comparison catalog read"),
            };
            drop(dispatched);
            assert_ne!(send_epoch, epoch);

            let replacement = catalog(requested, "replaced-file", &["exact.table"]);
            if tool == NativeTool::SchemaDiff {
                rt.state.native_transfer.schema_catalog_read_completed(
                    send_epoch,
                    Source,
                    Ok(replacement),
                );
            } else {
                rt.state
                    .native_transfer
                    .read_completed(send_epoch, Source, Ok(replacement));
            }
            assert!(rt.state.native_transfer.source.catalog.is_none());
            assert!(rt.state.native_transfer.source.error.is_some());
            assert_eq!(
                rt.state.native_transfer.target.catalog.as_ref(),
                Some(&target_catalog)
            );
        }
    }
}
