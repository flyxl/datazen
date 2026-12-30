//! Named choices for the existing SQLite Transfer catalog; choosing never applies data.
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::{TransferChoice, TransferSide};
use rune::{col, tok, El, ScrollSpec};

pub(super) fn mount(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let (epoch, catalog) = state.native_transfer.sqlite_transfer_catalog_lease(side)?;
    let prefix = side.key();
    let mut options = col()
        .w_full()
        .max_h(96.0)
        .gap(2.0)
        .key(format!("native-transfer-{prefix}-sqlite-table-options"))
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for table in &catalog.tables {
        let selected = catalog.choice.table.as_ref() == Some(table);
        let caption = if selected {
            format!("✓ {table}")
        } else {
            table.clone()
        };
        let choice = TransferChoice {
            requested_scope: None,
            connection_id: catalog.choice.connection_id.clone(),
            table: Some(table.clone()),
        };
        let identity = catalog.identity.clone();
        options = options.child(
            super::button(
                format!("native-transfer-{prefix}-pick-table-{table}"),
                caption,
                theme,
                move |s| s.choose_sqlite_transfer_table(side, epoch, &identity, choice.clone()),
            )
            .w_full(),
        );
    }
    Some(options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_transfer::TransferCatalog;
    use datazen_ui_api::{
        AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct CatalogOnly(Rc<RefCell<Vec<AdapterJob>>>);
    datazen_ui_api::default_desktop_ports!(CatalogOnly);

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

    impl DesktopAdapter for CatalogOnly {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(job, AdapterJob::ReadNamedFileTransferTable { .. }));
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
        super::super::view(
            state,
            crate::ui::theme::app_theme(false),
            false,
            &mut Vec::new(),
        )
    }

    #[test]
    fn mounted_sqlite_transfer_chooses_nonadjacent_literal_table_without_running_transfer() {
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(CatalogOnly(jobs.clone()));
        let source = TransferChoice {
            requested_scope: None,
            connection_id: "source".into(),
            table: Some("first".into()),
        };
        let target = TransferChoice {
            requested_scope: None,
            connection_id: "target".into(),
            table: Some("unchanged".into()),
        };
        let catalog = |choice: TransferChoice, identity: &str, names: &[&str]| TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice,
            identity: identity.into(),
            tables: names.iter().map(|n| (*n).into()).collect(),
            columns: vec!["id".into()],
            column_types: Vec::new(),
            primary_keys: vec!["id".into()],
            read_only: false,
            sql_scope: None,
        };
        state.native_transfer.source.active = Some(source.clone());
        state.native_transfer.source.catalog = Some(catalog(
            source,
            "source-file",
            &["first", "second", "third.table"],
        ));
        state.native_transfer.target.active = Some(target.clone());
        let target_catalog = catalog(target, "target-file", &["unchanged"]);
        state.native_transfer.target.catalog = Some(target_catalog.clone());
        let mut rt = Runtime::new(state, view, (1000.0, 850.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        let (x, y) = rt
            .find("native-transfer-source-pick-table-third.table")
            .expect("actual named table");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        let desired = TransferChoice {
            requested_scope: None,
            connection_id: "source".into(),
            table: Some("third.table".into()),
        };
        let list = jobs.borrow();
        assert_eq!(list.len(), 1);
        let epoch = match &list[0] {
            AdapterJob::ReadNamedFileTransferTable {
                epoch,
                side: TransferSide::Source,
                choice,
                expected_identity,
            } => {
                assert_eq!(expected_identity, "source-file");
                assert_eq!(choice, &desired);
                *epoch
            }
            _ => panic!("expected source catalog read"),
        };
        drop(list);
        rt.state.choose_sqlite_transfer_table(
            TransferSide::Source,
            epoch.wrapping_sub(1),
            "source-file",
            desired.clone(),
        );
        assert_eq!(jobs.borrow().len(), 1);
        rt.state.native_transfer.read_completed(
            epoch,
            TransferSide::Source,
            Ok(catalog(
                desired.clone(),
                "source-file",
                &["first", "second", "third.table"],
            )),
        );
        assert_eq!(
            rt.state.native_transfer.source.active.as_ref(),
            Some(&desired)
        );
        assert_eq!(
            rt.state.native_transfer.target.catalog.as_ref(),
            Some(&target_catalog)
        );
        let another = TransferChoice {
            requested_scope: None,
            connection_id: "source".into(),
            table: Some("second".into()),
        };
        rt.state.choose_sqlite_transfer_table(
            TransferSide::Source,
            epoch,
            "source-file",
            another.clone(),
        );
        assert_eq!(jobs.borrow().len(), 2);
        rt.state.native_transfer.read_completed(
            epoch.wrapping_add(1),
            TransferSide::Source,
            Ok(catalog(another, "replacement-file", &["second"])),
        );
        assert!(rt.state.native_transfer.source.catalog.is_none());
        assert!(rt.state.native_transfer.source.error.is_some());
    }
}
