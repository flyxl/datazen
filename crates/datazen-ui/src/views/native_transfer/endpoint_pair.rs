//! Shared responsive endpoint frame for the mounted native migration tools.
//!
//! The frame arranges the existing live Source/Target controls. Eligibility,
//! catalog requests and tool-specific actions still belong to their callers.
use super::endpoint;
use crate::ui::layout::Flexible;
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
            .fit_width()
            .gap(INSET)
            .child(source.w(0.0).grow(1.0).shrink().min_w(0.0))
            .child(target.w(0.0).grow(1.0).shrink().min_w(0.0))
    } else {
        col()
            .fit_width()
            .gap(INSET)
            .child(source.min_w(0.0))
            .child(target.min_w(0.0))
    };
    crate::ui::layout::flexible_column(card)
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
            panic!("no row read in this endpoint frame test")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no writes in this endpoint frame test")
        }
    }

    impl datazen_ui_api::ports::TransferPort for CatalogOnly {
        fn supports_native_migration_profiles(
            &self,
            kind: datazen_ui_api::native_migration_profiles::Kind,
        ) -> bool {
            kind == datazen_ui_api::native_migration_profiles::Kind::Sync
        }

        fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
            crate::native_transfer_state::engines::test_engines()
        }

        fn supports_native_transfer(&self) -> bool {
            true
        }

        fn supports_native_data_sync(&self) -> bool {
            true
        }

        fn supports_native_data_sync_pair(&self, source: &str, target: &str) -> bool {
            source == target
        }
    }

    impl DesktopAdapter for CatalogOnly {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(
                job,
                AdapterJob::ReadNativeTransfer { .. }
                    | AdapterJob::ReadFileSchemaCatalog { .. }
                    | AdapterJob::NativeMigrationProfiles { .. }
            ));
            self.0.borrow_mut().push(job);
            true
        }
    }

    #[test]
    fn migration_sources_and_picker_follow_the_adapter() {
        let mut state = AppState::default();
        state.desktop_connections = Some(
            ["test-server", "unknown", "sqlite"]
                .into_iter()
                .map(|engine| ConnectionProfile {
                    id: engine.into(),
                    name: engine.into(),
                    engine: engine.into(),
                    host: None,
                })
                .collect(),
        );
        let choices = |state: &AppState| {
            super::super::available_profiles(state)
                .into_iter()
                .map(|profile| profile.id)
                .collect::<Vec<_>>()
        };
        assert!(!state.supports_migration_source("test-server"));
        assert!(choices(&state).is_empty());

        state.desktop = Box::new(CatalogOnly(Default::default()));
        assert!(state.supports_migration_source("test-server"));
        assert!(!state.supports_migration_source("unknown"));
        assert!(!state.supports_migration_source("missing"));
        assert_eq!(choices(&state), ["test-server", "sqlite"]);
        state.native_transfer.tool = NativeTool::SchemaDiff;
        assert_eq!(choices(&state), ["sqlite"]);
        state.native_transfer.tool = NativeTool::SyncPreview;
        assert_eq!(choices(&state), ["test-server", "sqlite"]);
    }

    fn mounted_tools(state: &AppState, _: &mut Cx<AppState>) -> El {
        crate::views::tools_sync::tools_page(
            state,
            crate::ui::theme::app_theme(false),
            false,
            &mut Vec::new(),
        )
    }

    #[test]
    fn headless_sync_wizard_switches_source_and_target_namespaces() {
        use datazen_ui_api::native_transfer::{NativeSqlScope, TransferCatalog, TransferChoice};

        fn mounted_wizard(state: &AppState, _: &mut Cx<AppState>) -> El {
            let mut overlays = Vec::new();
            let body = super::super::wizard_endpoints::view(state, false, 1000.0, &mut overlays);
            rune_kit::root(body, overlays)
        }

        fn capture_catalog(database: &str, schema: &str) -> TransferCatalog {
            let scope = NativeSqlScope {
                engine: "postgresql".into(),
                database: database.into(),
                schema: Some(schema.into()),
            };
            TransferCatalog {
                scope_databases: vec!["alternate".into(), "initial".into()],
                scope_schemas: vec!["audit".into(), "public".into()],
                choice: TransferChoice {
                    connection_id: "source".into(),
                    requested_scope: Some(scope.clone()),
                    table: None,
                },
                tables: Vec::new(),
                columns: Vec::new(),
                column_types: Vec::new(),
                primary_keys: Vec::new(),
                identity: database.into(),
                read_only: true,
                sql_scope: Some(scope),
            }
        }

        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(CatalogOnly(jobs.clone()));
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "source".into(),
            name: "Source".into(),
            engine: "postgresql".into(),
            host: None,
        }]);
        state.native_transfer.tool = NativeTool::SyncPreview;
        state
            .native_transfer
            .source
            .install_import_catalog(Some(capture_catalog("initial", "public")));
        let mut rt = Runtime::new(state, mounted_wizard, (1000.0, 700.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        let tap = |rt: &mut Runtime<AppState>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.settle_all();
        };
        tap(&mut rt, "data-sync-source-database-field-trigger");
        tap(&mut rt, "option0");
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Source,
            choice,
            allow_sql: true,
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected one source database read")
        };
        let requested = choice.requested_scope.unwrap();
        assert_eq!(requested.database, "alternate");
        assert_eq!(requested.schema, None);
        rt.state.native_transfer.read_completed(
            epoch,
            TransferSide::Source,
            Ok(capture_catalog("alternate", "public")),
        );
        rt.frame(0.0);
        rt.settle_all();

        tap(&mut rt, "data-sync-source-schema-field-trigger");
        tap(&mut rt, "option0");
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Source,
            choice,
            allow_sql: true,
            ..
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected one source schema read")
        };
        let requested = choice.requested_scope.unwrap();
        assert_eq!(requested.database, "alternate");
        assert_eq!(requested.schema.as_deref(), Some("audit"));
        assert!(rt.state.native_transfer.target.active.is_none());
        assert!(jobs.borrow().is_empty());

        rt.state.native_transfer.read_completed(
            epoch,
            TransferSide::Source,
            Ok(capture_catalog("alternate", "audit")),
        );
        rt.state.desktop_connections.as_mut().unwrap().extend([
            ConnectionProfile {
                id: "mysql".into(),
                name: "MySQL".into(),
                engine: "mysql".into(),
                host: None,
            },
            ConnectionProfile {
                id: "readonly".into(),
                name: "Read-only".into(),
                engine: "postgresql".into(),
                host: None,
            },
        ]);
        rt.state
            .choose_migration_connection(TransferSide::Target, "mysql".into());
        assert!(
            jobs.borrow().is_empty(),
            "an incompatible target cannot request a catalog"
        );
        let target = "data-sync-target-connection-field";
        rt.frame(0.0);
        rt.settle_all();
        tap(&mut rt, &format!("{target}-trigger"));
        let incompatible = format!("{target}-option-1");
        assert!(
            rt.find(&incompatible).is_some(),
            "incompatible target remains visible"
        );
        tap(&mut rt, &incompatible);
        assert!(
            jobs.borrow().is_empty(),
            "clicking an incompatible target does not start a read"
        );
        let press = |rt: &mut Runtime<AppState>, key| {
            rt.key(rune::KeyEvent {
                key,
                mods: rune::Mods::default(),
            });
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        };
        press(&mut rt, rune::Key::Escape);
        assert!(rt
            .presented_focus_key()
            .is_some_and(|key| key.ends_with(&format!("{target}-trigger"))));
        tap(&mut rt, &format!("{target}-trigger"));
        press(&mut rt, rune::Key::Home);
        press(&mut rt, rune::Key::Down);
        assert!(rt
            .presented_focus_key()
            .is_some_and(|key| key.ends_with(&format!("{target}-option-2"))));
        press(&mut rt, rune::Key::Enter);
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Target,
            choice,
            ..
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected one compatible target read")
        };
        assert_eq!(choice.connection_id, "readonly");
        let mut target = capture_catalog("target-db", "public");
        target.choice.connection_id = "readonly".into();
        target.choice.requested_scope = None;
        rt.state
            .native_transfer
            .read_completed(epoch, TransferSide::Target, Ok(target));
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("data-sync-target-read-only-hint").is_some());
        assert!(
            rt.state.native_sync_endpoints_ready(),
            "readonly targets can still be compared"
        );

        tap(&mut rt, "data-sync-target-database-field-trigger");
        tap(&mut rt, "option0");
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Target,
            choice,
            ..
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected a target database read")
        };
        let scope = choice.requested_scope.unwrap();
        assert_eq!(scope.database, "alternate");
        assert_eq!(scope.schema, None);
        let mut target = capture_catalog("alternate", "public");
        target.choice.connection_id = "readonly".into();
        rt.state
            .native_transfer
            .read_completed(epoch, TransferSide::Target, Ok(target));
        rt.frame(0.0);
        rt.settle_all();
        tap(&mut rt, "data-sync-target-schema-field-trigger");
        tap(&mut rt, "option0");
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Target,
            choice,
            ..
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected a target schema read")
        };
        let scope = choice.requested_scope.unwrap();
        assert_eq!(scope.database, "alternate");
        assert_eq!(scope.schema.as_deref(), Some("audit"));
        let mut target = capture_catalog("alternate", "audit");
        target.choice.connection_id = "readonly".into();
        rt.state
            .native_transfer
            .read_completed(epoch, TransferSide::Target, Ok(target));
        assert!(
            !rt.state.native_sync_endpoints_ready(),
            "sync rejects identical namespaces"
        );

        rt.state
            .choose_migration_connection(TransferSide::Source, "mysql".into());
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Source,
            ..
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected a replacement source read")
        };
        let mut mysql = capture_catalog("mysql-db", "public");
        mysql.choice.connection_id = "mysql".into();
        mysql.choice.requested_scope = None;
        mysql.sql_scope.as_mut().unwrap().engine = "mysql".into();
        rt.state
            .native_transfer
            .read_completed(epoch, TransferSide::Source, Ok(mysql));
        rt.frame(0.0);
        rt.settle_all();
        assert!(!rt.state.native_sync_endpoints_ready());
        assert!(rt.find("data-sync-target-session-error").is_some());
    }

    #[test]
    fn headless_transfer_wizard_changes_target_database_with_the_same_connection() {
        use datazen_ui_api::native_transfer::{NativeSqlScope, TransferCatalog, TransferChoice};

        fn mounted(state: &AppState, _: &mut Cx<AppState>) -> El {
            let mut overlays = Vec::new();
            let body = super::super::wizard_endpoints::view(state, false, 1000.0, &mut overlays);
            rune_kit::root(body, overlays)
        }

        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(CatalogOnly(jobs.clone()));
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "target".into(),
            name: "Target".into(),
            engine: "postgresql".into(),
            host: None,
        }]);
        state.native_transfer.tool = NativeTool::Transfer;
        let make_catalog = |database: &str, requested_scope| TransferCatalog {
            scope_databases: vec!["alternate".into(), "default".into()],
            scope_schemas: Vec::new(),
            choice: TransferChoice {
                requested_scope,
                connection_id: "target".into(),
                table: None,
            },
            tables: Vec::new(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            identity: database.into(),
            read_only: false,
            sql_scope: Some(NativeSqlScope {
                engine: "postgresql".into(),
                database: database.into(),
                schema: Some("staging".into()),
            }),
        };
        state
            .native_transfer
            .target
            .install_import_catalog(Some(make_catalog("default", None)));
        let mut rt = Runtime::new(state, mounted, (1000.0, 700.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        for key in ["data-transfer-target-database-field-trigger", "option0"] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            rt.settle_all();
        }
        let Some(AdapterJob::ReadNativeTransfer {
            epoch,
            side: TransferSide::Target,
            choice,
            allow_sql: true,
        }) = jobs.borrow_mut().pop()
        else {
            panic!("expected a new target catalog request");
        };
        assert_eq!(choice.connection_id, "target");
        let requested = choice.requested_scope.unwrap();
        assert_eq!(requested.database, "alternate");
        assert_eq!(requested.schema, None);
        let scope = NativeSqlScope {
            schema: Some("staging".into()),
            ..requested
        };
        rt.state
            .deliver_host_job(datazen_ui_api::AdapterDelivery::NativeTransferRead {
                epoch,
                side: TransferSide::Target,
                result: Ok(make_catalog("alternate", Some(scope.clone()))),
            });
        assert_eq!(
            rt.state
                .native_transfer
                .target
                .catalog
                .as_ref()
                .unwrap()
                .sql_scope
                .as_ref(),
            Some(&scope)
        );
        assert!(jobs.borrow().is_empty());
    }

    #[test]
    fn sync_profile_load_revalidates_both_saved_namespaces() {
        use datazen_ui_api::{
            native_migration_profiles::{
                Draft, Endpoint, Kind, Options, Reply, Request, Revision, Summary,
            },
            native_transfer::{NativeSqlScope, TransferCatalog},
            AdapterDelivery,
        };

        let endpoint = |id: &str, database: &str, schema: &str| Endpoint {
            connection_id: id.into(),
            database: Some(database.into()),
            schema: Some(schema.into()),
        };
        for (saved_schema, returned_schema, target_matches) in [
            (Some("staging"), "staging", true),
            (Some("staging"), "public", false),
            (None, "public", true),
            (Some(""), "public", true),
        ] {
            let jobs = Rc::new(RefCell::new(Vec::new()));
            let mut state = AppState::default();
            state.desktop = Box::new(CatalogOnly(jobs.clone()));
            state.desktop_connections = Some(
                ["source", "target"]
                    .map(|id| ConnectionProfile {
                        id: id.into(),
                        name: id.into(),
                        engine: "postgresql".into(),
                        host: None,
                    })
                    .to_vec(),
            );
            state.native_transfer.tool = NativeTool::SyncPreview;
            let source = endpoint("source", "read_db", "audit");
            let target = Endpoint {
                connection_id: "target".into(),
                database: Some("write_db".into()),
                schema: saved_schema.map(str::to_owned),
            };
            let revision = Revision {
                id: "profile".into(),
                updated_at: "fixture".into(),
            };
            state.native_transfer.profiles.selected = Some(revision.clone());
            state.load_migration_profile();
            let Some(AdapterJob::NativeMigrationProfiles {
                epoch,
                kind: Kind::Sync,
                request: Request::Load(selected),
            }) = jobs.borrow_mut().pop()
            else {
                panic!("expected a request to load the selected profile");
            };
            assert_eq!(selected, revision);
            state.deliver_host_job(AdapterDelivery::NativeMigrationProfiles {
                epoch,
                kind: Kind::Sync,
                result: Ok(Reply::Loaded {
                    profile: Summary {
                        name: "Saved sync".into(),
                        revision,
                    },
                    draft: Draft {
                        name: "Saved sync".into(),
                        source: source.clone(),
                        target: Some(target.clone()),
                        tables: Vec::new(),
                        options: Options::Sync(Default::default()),
                    },
                }),
            });

            let reads = jobs.take();
            assert_eq!(reads.len(), 2);
            for (job, (expected_side, saved)) in reads.into_iter().zip([
                (TransferSide::Source, source),
                (TransferSide::Target, target),
            ]) {
                let AdapterJob::ReadNativeTransfer {
                    epoch,
                    side,
                    choice,
                    allow_sql: true,
                } = job
                else {
                    panic!("expected a live SQL catalog read");
                };
                let mut scope = NativeSqlScope {
                    engine: "postgresql".into(),
                    database: saved.database.unwrap(),
                    schema: saved.schema.filter(|schema| !schema.is_empty()),
                };
                assert_eq!(side, expected_side);
                assert_eq!(choice.connection_id, saved.connection_id);
                assert_eq!(choice.requested_scope.as_ref(), Some(&scope));
                if side == TransferSide::Target {
                    scope.schema = Some(returned_schema.into());
                }
                state.deliver_host_job(AdapterDelivery::NativeTransferRead {
                    epoch,
                    side,
                    result: Ok(TransferCatalog {
                        scope_databases: vec![scope.database.clone()],
                        scope_schemas: scope.schema.iter().cloned().collect(),
                        choice,
                        tables: Vec::new(),
                        columns: Vec::new(),
                        column_types: Vec::new(),
                        primary_keys: Vec::new(),
                        identity: scope.database.clone(),
                        read_only: false,
                        sql_scope: Some(scope),
                    }),
                });
                if side == TransferSide::Source {
                    assert!(state.native_transfer.profiles.busy());
                }
            }
            let form = &state.native_transfer.profiles;
            assert!(!form.busy());
            assert_eq!(form.status == Some("profile.loaded"), target_matches);
            assert_eq!(form.error.is_none(), target_matches);
        }
    }

    #[test]
    fn mounted_native_migration_tools_share_responsive_endpoints_and_keep_catalog_routes() {
        for (tool, main_action, card) in [
            (
                NativeTool::Transfer,
                "native-transfer-review",
                "native-transfer-endpoints-card",
            ),
            (
                NativeTool::SchemaDiff,
                "native-schema-compare",
                "native-schema-endpoints-card",
            ),
            (
                NativeTool::SyncPreview,
                "native-sync-compare",
                "native-sync-endpoints-card",
            ),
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
                assert!(
                    jobs.borrow().is_empty(),
                    "layout alone must not start a job"
                );
                let (x, y) = rt.find(chosen).expect("same real Target picker");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.0);
                rt.settle_all();
                let dispatched = jobs.borrow();
                assert_eq!(dispatched.len(), 1, "each selection starts one scoped read");
                match (&dispatched[0], tool) {
                    (
                        AdapterJob::ReadFileSchemaCatalog {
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
