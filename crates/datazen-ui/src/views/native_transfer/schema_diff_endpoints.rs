//! Schema Diff-only retry ownership for the shared live endpoint picker.
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::TransferSide;
use rune::{tok, El};

/// Real retry only for the current failed Schema Diff endpoint. The queued
/// action carries the precise side, epoch and original table choice.
pub(super) fn retry_action(state: &AppState, side: TransferSide, theme: tok::Theme) -> Option<El> {
    let (epoch, choice, file) = state.native_transfer.schema_catalog_retry_owner(side)?;
    Some(super::button(
        format!("native-schema-retry-{}", side.key()),
        crate::i18n::t("common.retry"),
        theme,
        move |s| s.retry_schema_catalog(side, epoch, choice.clone(), file.clone()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_transfer_state::NativeTool;
    use datazen_ui_api::ConnectionProfile;
    use rune::{Cx, Env, Runtime};

    use datazen_ui_api::{AdapterJob, ColumnFilter, ColumnSort, DesktopAdapter, TablePage};
    use std::{cell::RefCell, rc::Rc};

    struct Capture(Rc<RefCell<Vec<AdapterJob>>>);
    datazen_ui_api::default_desktop_ports!(Capture, except TransferPort);

    impl datazen_ui_api::ports::ConnectionPort for Capture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::TablePort for Capture {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("no table row reads")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no writes")
        }
    }

    impl datazen_ui_api::ports::TransferPort for Capture {
        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }
    }

    impl DesktopAdapter for Capture {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.0.borrow_mut().push(job);
            true
        }
    }

    const CARD: &str = "native-schema-endpoints-card";

    fn mounted_view(state: &AppState, _: &mut Cx<AppState>) -> El {
        super::super::view(
            state,
            crate::ui::theme::app_theme(false),
            false,
            &mut Vec::new(),
        )
    }

    fn geometry(width: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let mut state = AppState::default();
        state.desktop = Box::new(Capture(Default::default()));
        state.native_transfer.tool = NativeTool::SchemaDiff;
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "owned-sqlite".into(),
            name: "Owned SQLite".into(),
            engine: "sqlite".into(),
            host: None,
        }]);
        let mut rt = Runtime::new(state, mounted_view, (width, 640.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let rect = |key: &str| {
            rt.elements()
                .into_iter()
                .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
                .unwrap_or_else(|| panic!("mounted Schema Diff missing {key}"))
                .rect
        };
        for control in [
            "native-transfer-source-profile-owned-sqlite",
            "native-transfer-target-profile-owned-sqlite",
            "native-schema-scope",
            "native-schema-compare",
        ] {
            assert!(rect(control)[2] > 0.0, "expected real existing {control}");
        }
        (
            rect(CARD),
            rect("native-transfer-source"),
            rect("native-transfer-target"),
        )
    }

    #[test]
    fn mounted_schema_diff_retries_one_current_failed_endpoint_and_ignores_stale_delivery() {
        use datazen_ui_api::native_transfer::{TransferCatalog, TransferChoice};
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(Capture(jobs.clone()));
        state.native_transfer.tool = NativeTool::SchemaDiff;
        let source = TransferChoice {
            requested_scope: None,
            connection_id: "source".into(),
            table: None,
        };
        let failure = |message: &str, file: Option<&str>| {
            datazen_ui_api::native_transfer::FileSchemaCatalogFailure {
                message: message.into(),
                retry_file: file.map(str::to_owned),
            }
        };
        let target = TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice: TransferChoice {
                requested_scope: None,
                connection_id: "target".into(),
                table: Some("target table".into()),
            },
            tables: vec!["target table".into()],
            columns: vec!["id".into()],
            column_types: Vec::new(),
            primary_keys: vec!["id".into()],
            identity: "target-id".into(),
            read_only: true,
            sql_scope: None,
        };
        state.native_transfer.target.catalog = Some(target.clone());
        state.choose_transfer(TransferSide::Source, source.clone());
        let old = match &jobs.borrow()[0] {
            AdapterJob::ReadFileSchemaCatalog {
                epoch,
                expected_file: None,
                ..
            } => *epoch,
            _ => panic!("wrong initial job"),
        };
        state.native_transfer.schema_catalog_read_completed(
            old,
            TransferSide::Source,
            Err(failure("owned failure", Some("source-id"))),
        );
        let mut rt = Runtime::new(state, mounted_view, (900.0, 640.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        let (x, y) = rt
            .find("native-schema-retry-source")
            .expect("real Schema Diff retry control");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("native-schema-retry-source").is_none());
        rt.state.retry_schema_catalog(
            TransferSide::Source,
            old,
            source.clone(),
            "source-id".into(),
        );
        let list = jobs.borrow();
        assert_eq!(list.len(), 2);
        let fresh = match &list[1] {
            AdapterJob::ReadFileSchemaCatalog {
                epoch,
                side: TransferSide::Source,
                choice,
                expected_file,
            } => {
                assert_eq!(choice, &source);
                assert_eq!(expected_file.as_deref(), Some("source-id"));
                *epoch
            }
            _ => panic!("wrong retry scope"),
        };
        drop(list);
        assert_ne!(fresh, old);
        rt.state.native_transfer.schema_catalog_read_completed(
            old,
            TransferSide::Source,
            Err(failure("stale", None)),
        );
        rt.state.native_transfer.schema_catalog_read_completed(
            fresh,
            TransferSide::Target,
            Err(failure("wrong side", None)),
        );
        assert!(rt.state.native_transfer.source.loading);
        assert!(rt.state.native_transfer.source.error.is_none());
        rt.state.native_transfer.schema_catalog_read_completed(
            fresh,
            TransferSide::Source,
            Ok(TransferCatalog {
                scope_databases: Vec::new(),
                scope_schemas: Vec::new(),
                choice: TransferChoice {
                    table: Some("named table".into()),
                    ..source.clone()
                },
                tables: vec!["named table".into()],
                columns: vec!["id".into()],
                column_types: Vec::new(),
                primary_keys: vec!["id".into()],
                identity: "source-id".into(),
                read_only: true,
                sql_scope: None,
            }),
        );
        assert!(!rt.state.native_transfer.source.loading);
        assert!(rt.state.native_transfer.source.catalog.is_some());
        assert_eq!(
            rt.state.native_transfer.target.catalog.as_ref(),
            Some(&target)
        );
        rt.state.choose_transfer(TransferSide::Source, source);
        let new_attempt = match &jobs.borrow()[2] {
            AdapterJob::ReadFileSchemaCatalog {
                epoch,
                expected_file: None,
                ..
            } => *epoch,
            _ => panic!("explicit reselection needs a new initial file observation"),
        };
        rt.state.native_transfer.schema_catalog_read_completed(
            new_attempt,
            TransferSide::Source,
            Err(failure("Select the connection again.", None)),
        );
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("native-schema-retry-source").is_none());
        assert_eq!(
            rt.state.native_transfer.source.error.as_deref(),
            Some("Select the connection again.")
        );
        assert_eq!(
            rt.state.native_transfer.target.catalog.as_ref(),
            Some(&target)
        );
    }

    #[test]
    fn mounted_schema_diff_keeps_live_endpoint_controls_side_by_side_at_wide_width() {
        let (card, source, target) = geometry(900.0);
        assert!((source[1] - target[1]).abs() < 1.0);
        assert!((source[2] - target[2]).abs() < 1.0);
        assert!(source[2] > 0.0 && target[0] >= source[0] + source[2] + 23.0);
        assert!(target[0] + target[2] <= card[0] + card[2]);
    }

    #[test]
    fn mounted_schema_diff_stacks_the_same_controls_at_compact_width() {
        let (card, source, target) = geometry(560.0);
        assert!((source[0] - target[0]).abs() < 1.0);
        assert!((source[2] - target[2]).abs() < 1.0);
        assert!(source[2] > 0.0 && target[1] >= source[1] + source[3] + 23.0);
        assert!(target[0] + target[2] <= card[0] + card[2]);
    }
}
