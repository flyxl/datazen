//! Shared responsive endpoint frame for the mounted native migration tools.
//!
//! The frame arranges the existing live Source/Target controls. Eligibility,
//! catalog requests and tool-specific actions still belong to their callers.
use super::endpoint;
use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::TransferSide;
use rune::{col, row, tok, El};

const WIDE: f32 = 768.0;
const INSET: f32 = 24.0;

fn card_key(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "native-transfer-endpoints-card",
        NativeTool::SchemaDiff => "native-schema-endpoints-card",
        NativeTool::SyncPreview => "native-sync-endpoints-card",
    }
}

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let card = card_key(state.native_transfer.tool);
    let wide = rune::memo::layout_with(card, |rect| rect[2] >= WIDE).unwrap_or(false);
    let colors = crate::ui::theme::colors(dark);
    let source = endpoint(state, TransferSide::Source, theme);
    let target = endpoint(state, TransferSide::Target, theme);
    let pair = if wide {
        row()
            .w_full()
            .min_w(0.0)
            .gap(INSET)
            .child(source.w(0.0).grow(1.0).shrink().min_w(0.0))
            .child(target.w(0.0).grow(1.0).shrink().min_w(0.0))
    } else {
        col()
            .w_full()
            .min_w(0.0)
            .gap(INSET)
            .child(source.min_w(0.0))
            .child(target.min_w(0.0))
    };
    col()
        .key(card)
        .w_full()
        .min_w(0.0)
        .padding(INSET)
        .radius(8.0)
        .fill(colors.surface_alt)
        .border(1.0, colors.edge)
        .border_layout()
        .child(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };
    use rune::{Cx, Env, Runtime};
    use std::{cell::RefCell, rc::Rc};

    struct CatalogOnly(Rc<RefCell<Vec<AdapterJob>>>);

    impl DesktopAdapter for CatalogOnly {
        fn supports_native_transfer(&self) -> bool {
            true
        }

        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("no row read in this endpoint frame test")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no writes in this endpoint frame test")
        }

        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(
                job,
                AdapterJob::ReadNativeTransfer { .. } | AdapterJob::ReadSqliteSchemaCatalog { .. }
            ));
            self.0.borrow_mut().push(job);
            true
        }
    }

    fn mounted_tools(state: &AppState, _: &mut Cx<AppState>) -> El {
        crate::views::tools_sync::tools_page(
            state, crate::ui::theme::app_theme(false), false, &mut Vec::new(),
        )
    }

    #[test]
    fn mounted_native_migration_tools_share_responsive_endpoints_and_keep_catalog_routes() {
        for (tool, main_action, card) in [
            (NativeTool::Transfer, "native-transfer-review", "native-transfer-endpoints-card"),
            (NativeTool::SchemaDiff, "native-schema-compare", "native-schema-endpoints-card"),
            (NativeTool::SyncPreview, "native-sync-compare", "native-sync-endpoints-card"),
        ] {
            for (width, wide) in [(900.0, true), (560.0, false)] {
                let jobs = Rc::new(RefCell::new(Vec::new()));
                let mut state = AppState::default();
                state.desktop = Box::new(CatalogOnly(jobs.clone()));
                state.desktop_connections = Some(vec![ConnectionProfile {
                    id: "owned-sqlite".into(),
                    name: "Owned SQLite".into(),
                    engine: "sqlite".into(),
                    host: None,
                }]);
                state.native_transfer.tool = tool;
                let mut rt =
                    Runtime::new(state, mounted_tools, (width, 640.0), Env::new(false, 1.0));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(0.0);
                let rect = |key: &str| {
                    rt.elements()
                        .into_iter()
                        .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
                        .unwrap_or_else(|| panic!("mounted {card} missing {key} at {width}"))
                        .rect
                };
                let frame = rect(card);
                let source = rect("native-transfer-source");
                let target = rect("native-transfer-target");
                assert!(source[2] > 0.0 && (source[2] - target[2]).abs() < 1.0);
                assert!(source[0] >= frame[0] && target[0] + target[2] <= frame[0] + frame[2]);
                if wide {
                    assert!((source[1] - target[1]).abs() < 1.0);
                    assert!(target[0] >= source[0] + source[2] + INSET - 1.0);
                } else {
                    assert!((source[0] - target[0]).abs() < 1.0);
                    assert!(target[1] >= source[1] + source[3] + INSET - 1.0);
                }
                assert!(rect(main_action)[2] > 0.0);
                let chosen = "native-transfer-target-profile-owned-sqlite";
                assert!(rect("native-transfer-source-profile-owned-sqlite")[2] > 0.0);
                assert!(rect(chosen)[2] > 0.0);
                assert!(jobs.borrow().is_empty(), "layout alone must not start a job");
                let (x, y) = rt.find(chosen).expect("same real Target picker");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.0);
                rt.settle_all();
                let dispatched = jobs.borrow();
                assert_eq!(dispatched.len(), 1, "each selection starts one scoped read");
                match (&dispatched[0], tool) {
                    (
                        AdapterJob::ReadSqliteSchemaCatalog {
                            side: TransferSide::Target,
                            choice,
                            expected_file: None,
                            ..
                        },
                        NativeTool::SchemaDiff,
                    ) => {
                        assert_eq!(choice.connection_id, "owned-sqlite");
                        assert!(choice.table.is_none());
                    }
                    (
                        AdapterJob::ReadNativeTransfer {
                            side: TransferSide::Target,
                            choice,
                            allow_sql,
                            ..
                        },
                        NativeTool::Transfer | NativeTool::SyncPreview,
                    ) => {
                        assert_eq!(choice.connection_id, "owned-sqlite");
                        assert!(choice.table.is_none());
                        assert_eq!(*allow_sql, tool == NativeTool::Transfer);
                    }
                    _ => panic!("endpoint frame must preserve existing mode-specific dispatch"),
                }
                assert!(rt.state.native_transfer.source.active.is_none());
            }
        }
    }
}
