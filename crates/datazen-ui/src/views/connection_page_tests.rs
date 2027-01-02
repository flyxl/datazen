use rune::{Cx, El, Env, Runtime};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crate::{state_def::AppState, types::Section};

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing control {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| node.key.as_deref() == Some(key) && !node.exiting)
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("missing layout element {key}"))
        .rect
}

fn assert_open_status_shares_the_content_lane(rt: &Runtime<AppState>, status_key: &str) {
    let status = rect(rt, status_key);
    let home = rect(rt, "connection-open-home-lane");
    let composition = rect(rt, "connection-open-composition");
    let details = rt
        .elements()
        .iter()
        .filter(|element| {
            matches!(
                element.key.as_deref(),
                Some("connection-open-composition")
                    | Some("connection-open-error")
                    | Some("connection-open-home-lane")
                    | Some("connection-list")
            ) && !element.exiting
        })
        .map(|element| {
            format!(
                "{}={:?}",
                element.key.as_deref().unwrap_or(""),
                element.rect
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(status[0], home[0]);
    assert!(
        status[2] >= home[2],
        "open status should cover the home width ({status_key}): status={status:?}, home={home:?}; {details}"
    );
    assert!(
        (status[1] + status[3] - home[1]).abs() <= 1.0,
        "open status and home should be contiguous: status={status:?}, home={home:?}, composition={composition:?}; {details}"
    );
    assert!(
        (status[3] - home[3]).abs() <= 1.0,
        "open status and home should share the lane: status={status:?}, home={home:?}"
    );
}

fn assert_pending_status_fills_content_lane(rt: &Runtime<AppState>, status_key: &str) {
    let status = rect(rt, status_key);
    let page = rect(rt, "datazen-page");
    for (actual, expected) in status.into_iter().zip(page) {
        assert!(
            (actual - expected).abs() <= 1.0,
            "connecting state fills the content lane: {status_key}={status:?}, page={page:?}"
        );
    }
    assert!(!has_key(rt, "connection-open-home-lane"));
    assert!(!has_key(rt, "connection-list"));
}

fn page(rt: &Runtime<AppState>, section: Section, key: &str) {
    assert_eq!(rt.state.active, section);
    assert!(has_key(rt, key), "expected {key} for {section:?}");
}

fn connection_page(state: &AppState, cx: &mut Cx<AppState>) -> El {
    super::connection_page::connection_page(state, cx)
}

struct RefreshAdapter {
    list_calls: Rc<Cell<usize>>,
    list_failures: usize,
    jobs: Rc<RefCell<Vec<datazen_ui_api::AdapterJob>>>,
    connection: datazen_ui_api::ConnectionProfile,
    navigator_attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
}

datazen_ui_api::default_desktop_ports!(RefreshAdapter);

impl datazen_ui_api::ports::ConnectionPort for RefreshAdapter {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        let calls = self.list_calls.get() + 1;
        self.list_calls.set(calls);
        if calls <= self.list_failures {
            return Err("Synthetic connection list failure".into());
        }
        Ok(vec![self.connection.clone()])
    }

    fn native_navigator_objects_attachment(
        &self,
    ) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
        self.navigator_attachment.clone()
    }
}

impl datazen_ui_api::ports::TablePort for RefreshAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl datazen_ui_api::DesktopAdapter for RefreshAdapter {
    fn begin_job(&mut self, job: datazen_ui_api::AdapterJob) -> bool {
        let is_open = matches!(job, datazen_ui_api::AdapterJob::OpenConnection { .. });
        self.jobs.borrow_mut().push(job);
        is_open
    }
}

#[test]
fn mounted_refresh_reloads_connection_inventory_and_open_sql_catalog() {
    let connection = datazen_ui_api::ConnectionProfile {
        id: "live".into(),
        name: "Live".into(),
        engine: "sqlite".into(),
        host: None,
    };
    let list_calls = Rc::new(Cell::new(0));
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(RefreshAdapter {
        list_calls: list_calls.clone(),
        list_failures: 0,
        jobs: jobs.clone(),
        connection: connection.clone(),
        navigator_attachment: None,
    });
    state.desktop_connections = Some(vec![connection]);
    state.desktop_connection = Some("live".into());
    state.desktop_catalog = Some(datazen_ui_api::Catalog {
        databases: Vec::new(),
    });

    let mut rt = Runtime::new(
        state,
        connection_page,
        (1440.0, 900.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    click(&mut rt, "tree-refresh");

    assert_eq!(list_calls.get(), 1);
    assert!(jobs.borrow().iter().any(|job| {
        matches!(job, datazen_ui_api::AdapterJob::OpenConnection { id, .. } if id == "live")
    }));
    assert!(rt.state.connect_loading.is_some());
}

#[test]
fn failed_inventory_retry_keeps_focus_and_recovers_the_main_page() {
    let mut state = AppState::default();
    let list_calls = Rc::new(Cell::new(0));
    state.desktop = Box::new(RefreshAdapter {
        list_calls: list_calls.clone(),
        list_failures: 2,
        jobs: Rc::default(),
        connection: datazen_ui_api::ConnectionProfile {
            id: "recovered".into(),
            name: "Recovered".into(),
            engine: "sqlite".into(),
            host: None,
        },
        navigator_attachment: None,
    });
    state.sync_desktop_connections();
    let mut rt = Runtime::new(
        state,
        super::main::main_page,
        (960.0, 640.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    assert!(has_key(&rt, "main-load-error"));
    click(&mut rt, "main-load-retry");
    assert_eq!(list_calls.get(), 2);
    assert!(has_key(&rt, "main-load-error"));
    assert!(rt.elements().iter().any(|node| {
        node.key.as_deref() == Some("main-load-retry") && node.focused && !node.exiting
    }));

    rt.key(rune::KeyEvent::from(rune::Key::Enter));
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(list_calls.get(), 3);
    assert!(!has_key(&rt, "main-load-error"));
    assert!(has_key(&rt, "connection-recovered"));
}

#[test]
fn mounted_rail_routes_each_entry_and_only_shows_the_database_tree_in_database_context() {
    let mut rt = Runtime::new(
        AppState::default(),
        connection_page,
        (1440.0, 900.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    assert!(!has_key(&rt, "object-tree"));

    click(&mut rt, "rail-workflows");
    page(&rt, Section::Workflows, "workflow-workspace");
    assert!(!has_key(&rt, "object-tree"));

    click(&mut rt, "rail-dashboards");
    page(&rt, Section::Dashboards, "dashboards-page");

    click(&mut rt, "rail-workspace");
    page(&rt, Section::WorkspacePages, "workspace-view");

    click(&mut rt, "rail-wapps");
    page(&rt, Section::Wapps, "extension-management-page");

    click(&mut rt, "rail-settings");
    page(&rt, Section::Settings, "settings-page");
    assert!(!has_key(&rt, "object-tree"));

    // Settings inserts a titlebar control and moves the menu's existing
    // controls. Finish that transition before hit-testing Back, as a user
    // clicking its visible, settled position would. The runtime still sends
    // real pointer move/down/up events; do not bypass the routed action.
    rt.try_click("settings-back")
        .expect("Settings Back is mounted and visibly clickable");
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    page(&rt, Section::Wapps, "extension-management-page");
    assert!(
        rt.elements().iter().any(|node| {
            node.key.as_deref() == Some("rail-settings") && node.focused && !node.exiting
        }),
        "Settings Back restores focus to the rail's Settings entry"
    );

    click(&mut rt, "rail-connections");
    page(&rt, Section::Connections, "connection-list");
    assert!(!has_key(&rt, "object-tree"));

    rt.state.desktop_catalog = Some(datazen_ui_api::Catalog {
        databases: Vec::new(),
    });
    rt.invalidate();
    rt.frame(0.0);
    assert!(has_key(&rt, "object-tree"));

    click(&mut rt, "rail-workflows");
    page(&rt, Section::Workflows, "workflow-workspace");
    assert!(!has_key(&rt, "object-tree"));

    click(&mut rt, "rail-connections");
    page(&rt, Section::Workspace, "object-tree");
}

#[test]
fn pending_connection_ignores_stale_failure_and_allows_current_failure_retry() {
    use datazen_ui_api::{AdapterDelivery, BuiltinLanguage};

    let connection = datazen_ui_api::ConnectionProfile {
        id: "pending".into(),
        name: "Pending".into(),
        engine: "sqlite".into(),
        host: None,
    };
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(RefreshAdapter {
        list_calls: Rc::default(),
        list_failures: 0,
        jobs: jobs.clone(),
        connection: connection.clone(),
        navigator_attachment: None,
    });
    state.desktop_connections = Some(vec![connection]);
    let mut rt = Runtime::new(
        state,
        |state, cx| {
            crate::i18n::with_language(BuiltinLanguage::English, || connection_page(state, cx))
        },
        (960.0, 720.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    click(&mut rt, "connection-pending");
    let generation = rt.state.connect_loading.expect("connection pending");
    assert!(has_key(&rt, "connection-open-pending"));
    assert!(has_key(&rt, "connection-open-spinner"));
    assert!(has_key(&rt, "connection-open-label"));
    assert_pending_status_fills_content_lane(&rt, "connection-open-pending");
    assert_eq!(
        rt.state.connecting_connection_id.as_deref(),
        Some("pending")
    );
    assert!(rt.state.recent_connection_ids.is_empty());
    assert!(has_key(&rt, "nav-tree-loading-conn:pending"));
    assert!(!has_key(&rt, "nav-conn-recent-pending"));
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some("datazen-titlebar-label"))
            .and_then(|node| node.text),
        Some("Pending - SQLite - DataZen".into())
    );

    rt.state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: generation.wrapping_sub(1),
            id: "pending".into(),
            catalog: Err("Stale fixture failure".into()),
        });
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(rt.state.connect_loading, Some(generation));
    assert_eq!(
        rt.state.connecting_connection_id.as_deref(),
        Some("pending")
    );
    assert!(has_key(&rt, "connection-open-pending"));
    assert!(!has_key(&rt, "desktop-adapter-banner"));

    rt.state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation,
            id: "pending".into(),
            catalog: Err("The database connection through the tunnel failed.".into()),
        });
    rt.invalidate();
    rt.frame(0.0);
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.connect_loading, None);
    assert_eq!(rt.state.connecting_connection_id, None);
    assert!(rt.state.recent_connection_ids.is_empty());
    assert!(has_key(&rt, "connection-open-error"));
    assert!(has_key(&rt, "connection-open-error-message"));
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some("connection-open-error-detail") && !node.exiting)
            .and_then(|node| node.text),
        Some("The database connection through the tunnel failed.".into())
    );
    assert!(has_key(&rt, "connection-open-retry"));
    assert!(has_key(&rt, "connection-open-close"));
    assert!(has_key(&rt, "connection-list"));
    assert_open_status_shares_the_content_lane(&rt, "connection-open-error");
    assert!(!has_key(&rt, "desktop-adapter-banner"));

    click(&mut rt, "connection-open-retry");
    let retry_generation = rt
        .state
        .connect_loading
        .expect("Retry starts a new open request");
    assert!(rt.state.desktop_error.is_none());
    assert_ne!(retry_generation, generation);
    assert!(has_key(&rt, "connection-open-pending"));
    assert!(!has_key(&rt, "desktop-adapter-banner"));
    assert_pending_status_fills_content_lane(&rt, "connection-open-pending");
    assert_eq!(
        rt.state.connecting_connection_id.as_deref(),
        Some("pending")
    );
    assert!(rt.state.recent_connection_ids.is_empty());
    assert_eq!(jobs.borrow().len(), 2);

    rt.state
        .deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: retry_generation,
            id: "pending".into(),
            catalog: Err(concat!(
                "The database connection through the tunnel failed.\n",
                "/private/fixture-path password=fixture-secret"
            )
            .into()),
        });
    rt.invalidate();
    rt.frame(0.0);
    assert!(!has_key(&rt, "connection-open-error-detail"));
    assert!(rt.elements().iter().all(|node| {
        node.text.as_deref().is_none_or(|text| {
            !text.contains("/private/fixture-path") && !text.contains("fixture-secret")
        })
    }));
    click(&mut rt, "connection-open-close");
    assert!(!has_key(&rt, "connection-open-error"));
    assert!(has_key(&rt, "connection-list"));
    assert!(rt.state.connecting_connection_id.is_none());
    assert!(rt.state.failed_connection_open.is_none());
}

#[test]
fn ssh_open_refusal_shows_only_the_exact_localized_host_sentence() {
    use datazen_ui_api::{AdapterDelivery, BuiltinLanguage};
    for (language, expected) in [
        (BuiltinLanguage::English, "The SSH tunnel could not be opened."),
        (BuiltinLanguage::SimplifiedChinese, "无法打开 SSH 隧道。"),
    ] {
        let connection = datazen_ui_api::ConnectionProfile {
            id: "pending".into(),
            name: "Pending".into(),
            engine: "postgresql".into(),
            host: None,
        };
        let jobs = Rc::new(RefCell::new(Vec::new()));
        let mut state = AppState::default();
        state.desktop = Box::new(RefreshAdapter {
            list_calls: Rc::default(), list_failures: 0, jobs: jobs.clone(),
            connection: connection.clone(), navigator_attachment: None,
        });
        state.desktop_connections = Some(vec![connection]);
        let view: fn(&AppState, &mut rune::Cx<AppState>) -> rune::El = match language {
            BuiltinLanguage::English => |state, cx| {
                crate::i18n::with_language(BuiltinLanguage::English, || connection_page(state, cx))
            },
            BuiltinLanguage::SimplifiedChinese => |state, cx| {
                crate::i18n::with_language(BuiltinLanguage::SimplifiedChinese, || connection_page(state, cx))
            },
        };
        let mut rt = Runtime::new(state, view, (960.0, 720.0), Env::new(false, 1.0));
        rt.frame(0.0);
        click(&mut rt, "connection-pending");
        let generation = rt.state.connect_loading.expect("connection pending");
        rt.update(|state, _| state.deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation,
            id: "pending".into(),
            catalog: Err("The SSH tunnel could not be opened.".into()),
        }));
        rt.settle_all();
        rt.frame(0.0);
        assert!(has_key(&rt, "connection-open-error-message"));
        assert_eq!(
            rt.elements().into_iter()
                .find(|node| node.key.as_deref() == Some("connection-open-error-detail") && !node.exiting)
                .and_then(|node| node.text),
            Some(expected.into()),
        );
        assert!(rt.state.recent_connection_ids.is_empty());
        click(&mut rt, "connection-open-retry");
        let retry_generation = rt.state.connect_loading.expect("retry must request a new open");
        assert_ne!(retry_generation, generation);
        rt.update(|state, _| state.deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: retry_generation,
            id: "pending".into(),
            catalog: Err(concat!(
                "The SSH tunnel could not be opened.\n",
                "/private/synthetic-path password=synthetic-secret"
            ).into()),
        }));
        rt.settle_all();
        rt.frame(0.0);
        assert!(!has_key(&rt, "connection-open-error-detail"));
        assert!(has_key(&rt, "connection-open-error-message"));
        assert!(rt.elements().iter().all(|node| node.text.as_deref().is_none_or(|text|
            !text.contains("/private/synthetic-path") && !text.contains("synthetic-secret")
        )));
        assert!(rt.state.recent_connection_ids.is_empty());
        assert_eq!(jobs.borrow().len(), 2);
    }
}

#[test]
fn failed_connection_and_home_share_the_content_lane_at_640px() {
    use datazen_ui_api::AdapterDelivery;

    let connection = datazen_ui_api::ConnectionProfile {
        id: "narrow".into(),
        name: "Narrow".into(),
        engine: "sqlite".into(),
        host: None,
    };
    let mut state = AppState::default();
    state.desktop = Box::new(RefreshAdapter {
        list_calls: Rc::default(),
        list_failures: 0,
        jobs: Rc::default(),
        connection: connection.clone(),
        navigator_attachment: None,
    });
    state.desktop_connections = Some(vec![connection]);
    state.open_connection("narrow");
    let generation = state
        .connect_loading
        .expect("the adapter accepted the open");
    state.deliver_host_job(AdapterDelivery::ConnectionOpened {
        generation,
        id: "narrow".into(),
        catalog: Err("The database catalog could not be loaded through the tunnel.".into()),
    });

    let mut rt = Runtime::new(state, connection_page, (960.0, 640.0), Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(has_key(&rt, "connection-open-error"));
    assert_eq!(
        rt.elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some("connection-open-error-detail") && !node.exiting)
            .and_then(|node| node.text),
        Some("无法通过隧道加载数据库目录。".into())
    );
    assert!(has_key(&rt, "connection-open-retry"));
    assert!(has_key(&rt, "connection-open-close"));
    assert!(has_key(&rt, "connection-open-home-lane"));
    assert_open_status_shares_the_content_lane(&rt, "connection-open-error");
}

#[test]
fn connected_home_objects_action_opens_the_native_object_browser() {
    use datazen_ui_api::{
        native_navigator_objects::Attachment, AdapterDelivery, Catalog, DatabaseNode, SchemaNode,
    };

    let connection = datazen_ui_api::ConnectionProfile {
        id: "live".into(),
        name: "Live".into(),
        engine: "postgres".into(),
        host: None,
    };
    let mut state = AppState::default();
    state.desktop = Box::new(RefreshAdapter {
        list_calls: Rc::default(),
        list_failures: 0,
        jobs: Rc::default(),
        connection: connection.clone(),
        navigator_attachment: Some(Attachment {
            connection: "live".into(),
            generation: 1,
            attachment_token: "live-pool".into(),
            engine: "postgres".into(),
            quote_char: '"',
            default_database: Some("app".into()),
            object_kinds: vec![datazen_ui_api::ObjectKind::Function],
            object_databases: vec!["app".into()],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            file_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        }),
    });
    state.desktop_connections = Some(vec![connection]);
    state.open_connection("live");
    let generation = state
        .connect_loading
        .expect("the adapter accepted the open");
    assert_eq!(generation, 1);
    state.deliver_host_job(AdapterDelivery::ConnectionOpened {
        generation,
        id: "live".into(),
        catalog: Ok(Catalog {
            databases: vec![DatabaseNode {
                name: "app".into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: Vec::new(),
                    views: Vec::new(),
                }],
            }],
        }),
    });

    let mut rt = Runtime::new(state, connection_page, (960.0, 640.0), Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(has_key(&rt, "home-quick-objects"));
    click(&mut rt, "home-quick-objects");
    assert!(has_key(&rt, "object-browser-aside"));
    assert_eq!(
        rt.state.tabs.selected().map(|tab| tab.kind),
        Some(datazen_ui_api::TabKind::Object)
    );
}

#[test]
fn connected_home_returns_to_and_reopens_a_retained_recent_query_panel() {
    use datazen_ui_api::{AdapterDelivery, Catalog, DatabaseNode, SchemaNode};

    let connection = datazen_ui_api::ConnectionProfile {
        id: "live".into(),
        name: "Live".into(),
        engine: "postgres".into(),
        host: None,
    };
    let mut state = AppState::default();
    state.desktop = Box::new(RefreshAdapter {
        list_calls: Rc::default(),
        list_failures: 0,
        jobs: Rc::default(),
        connection: connection.clone(),
        navigator_attachment: None,
    });
    state.desktop_connections = Some(vec![connection]);
    state.open_connection("live");
    let generation = state
        .connect_loading
        .expect("the adapter accepted the open");
    state.deliver_host_job(AdapterDelivery::ConnectionOpened {
        generation,
        id: "live".into(),
        catalog: Ok(Catalog {
            databases: vec![DatabaseNode {
                name: "app".into(),
                schemas: vec![SchemaNode {
                    name: "public".into(),
                    tables: Vec::new(),
                    views: Vec::new(),
                }],
            }],
        }),
    });
    let query = state.open_query_tab("Query 1").expect("query tab opened");

    let mut rt = Runtime::new(state, connection_page, (960.0, 640.0), Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(has_key(&rt, "connected-home-button"));
    assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(query));

    click(&mut rt, "connected-home-button");
    assert!(rt.state.tabs.selected().is_none());
    assert_eq!(rt.state.tabs.tabs().len(), 1);
    let quick_action = rect(&rt, "home-quick-new-query");
    let action_section = rect(&rt, "home-connected-actions");
    assert!(
        (quick_action[3] - 88.0).abs() <= 0.5,
        "Native quick actions match the React 88px card height: {quick_action:?}"
    );
    assert!(
        (action_section[3] - 116.0).abs() <= 0.5,
        "Native action section includes the same 16px heading and 12px gap as React: {action_section:?}"
    );
    assert!(!has_key(&rt, "home-recent-title-i18n"));
    assert!(has_key(&rt, "connected-home-recent-panels"));
    assert!(has_key(
        &rt,
        &format!("connected-home-recent-panel-{query}")
    ));

    click(&mut rt, &format!("connected-home-recent-panel-{query}"));
    assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(query));
    assert!(!has_key(&rt, "connected-home-recent-panels"));
    assert!(has_key(&rt, "connected-home-button"));
}

#[test]
fn mounted_kv_home_uses_the_accepted_connection_owner_and_returns_to_real_landing() {
    use datazen_ui_api::{
        native_kv::{KvOverview, KvPage, KvReadKind, KvReply, KvTool},
        AdapterDelivery, AdapterJob, Catalog, ConnectionProfile, DesktopAdapter,
    };

    struct KvHomeAdapter {
        profile: ConnectionProfile,
        jobs: Rc<RefCell<Vec<AdapterJob>>>,
    }
    datazen_ui_api::default_desktop_ports!(KvHomeAdapter, except KeyValuePort, SqlWorkspacePort);
    impl datazen_ui_api::ports::ConnectionPort for KvHomeAdapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![self.profile.clone()])
        }
    }
    impl datazen_ui_api::ports::TablePort for KvHomeAdapter {}
    impl datazen_ui_api::ports::SqlWorkspacePort for KvHomeAdapter {
        fn supports_global_query_history(&self) -> bool {
            true
        }
    }
    impl datazen_ui_api::ports::KeyValuePort for KvHomeAdapter {
        fn native_kv_lease_generation(&self, id: &str, generation: u32) -> Option<u32> {
            (id == self.profile.id && generation == 1).then_some(17)
        }
        fn native_kv_foreground_generation(&self, id: &str) -> Option<u32> {
            (id == self.profile.id).then_some(17)
        }
    }
    impl DesktopAdapter for KvHomeAdapter {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            let accepted = match &job {
                AdapterJob::OpenConnection { id, .. } => id == &self.profile.id,
                AdapterJob::ReadKv(request) => {
                    request.connection_id == self.profile.id && request.session_generation == 17
                }
                _ => false,
            };
            self.jobs.borrow_mut().push(job);
            accepted
        }
    }

    for dark in [false, true] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            let profile = ConnectionProfile {
                id: "redis-profile".into(),
                name: "Redis home fixture".into(),
                engine: "redis".into(),
                host: None,
            };
            let jobs = Rc::new(RefCell::new(Vec::new()));
            let mut state = AppState::without_demo_data();
            state.desktop = Box::new(KvHomeAdapter {
                profile: profile.clone(),
                jobs: jobs.clone(),
            });
            state.desktop_connections = Some(vec![profile]);
            state.active = Section::Connections;
            let mut rt = Runtime::new(state, connection_page, size, Env::new(dark, 1.0));
            rt.frame(0.0);
            assert!(has_key(&rt, "conn-open-redis-profile"));
            assert!(has_key(&rt, "connections-home-hero"));
            assert!(!has_key(&rt, "native-kv-overview-page"));

            click(&mut rt, "conn-open-redis-profile");
            let generation = rt
                .state
                .connect_loading
                .expect("accepted real open request");
            assert_eq!(generation, 1);
            assert!(jobs.borrow().iter().any(|job| {
                matches!(job, AdapterJob::OpenConnection { id, .. } if id == "redis-profile")
            }));
            // A late/foreign generation is not an admitted owner.
            rt.state
                .deliver_host_job(AdapterDelivery::ConnectionOpened {
                    generation: generation + 1,
                    id: "redis-profile".into(),
                    catalog: Ok(Catalog { databases: vec![] }),
                });
            assert!(rt.state.native_kv.is_none());
            assert_eq!(rt.state.connect_loading, Some(generation));

            // The original, accepted worker receipt binds the actual KV port.
            rt.state
                .deliver_host_job(AdapterDelivery::ConnectionOpened {
                    generation,
                    id: "redis-profile".into(),
                    catalog: Ok(Catalog { databases: vec![] }),
                });
            let lookup = |overview: bool| {
                jobs.borrow()
                    .iter()
                    .find_map(|job| match job {
                        AdapterJob::ReadKv(request)
                            if matches!(&request.kind, KvReadKind::Tool(KvTool::Overview))
                                == overview =>
                        {
                            Some(request.clone())
                        }
                        _ => None,
                    })
                    .expect("real key-value read for accepted owner")
            };
            let scan = lookup(false);
            assert!(matches!(&scan.kind, KvReadKind::Scan { .. }));
            assert_eq!(
                (&*scan.connection_id, scan.session_generation),
                ("redis-profile", 17)
            );
            rt.state.deliver_host_job(AdapterDelivery::KvRead {
                request: scan,
                result: Ok(KvReply::Page(KvPage {
                    cursor: 0,
                    keys: vec![],
                    truncated: false,
                    writable: false,
                    create_typed_keys: false,
                    db_index: 0,
                    databases: vec![0, 2],
                    cluster: false,
                })),
            });
            let overview = lookup(true);
            assert_eq!(
                (&*overview.connection_id, overview.session_generation),
                ("redis-profile", 17)
            );
            rt.state.deliver_host_job(AdapterDelivery::KvRead {
                request: overview,
                result: Ok(KvReply::Overview(KvOverview {
                    summary: "Actual owner overview fixture".into(),
                    ..Default::default()
                })),
            });
            rt.invalidate();
            for _ in 0..12 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(rt.state.active, Section::Workspace);
            assert_eq!(
                rt.state.desktop_connection.as_deref(),
                Some("redis-profile")
            );
            assert_eq!(rt.state.kv_lease_generation(), Some(17));
            assert!(!rt.state.has_query_shortcut_context());
            assert!(rt.state.connected_global_history_owner().is_none());
            assert!(has_key(&rt, "native-kv-overview-page"));
            assert!(rt.elements().iter().any(|node| {
                node.key.as_deref() == Some("native-kv-overview-summary")
                    && node.text.as_deref() == Some("Actual owner overview fixture")
                    && !node.exiting
            }));
            assert!(!has_key(&rt, "connections-home-hero"));
            assert!(!has_key(&rt, "home-quick-new-query"));
            assert!(!has_key(&rt, "home-kv-connection-home"));
            let [x, y, w, h] = rect(&rt, "native-kv-overview-page");
            assert!(x >= -0.5 && y >= -0.5 && w > 0.0 && h > 0.0);
            assert!(x + w <= size.0 + 0.5 && y < size.1);

            // Navigation uses the real landing without painting a second driver
            // surface or losing the independently retained connection owner.
            rt.state.select(Section::Connections);
            rt.invalidate();
            for _ in 0..12 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(rt.state.active, Section::Connections);
            assert_eq!(
                rt.state.desktop_connection.as_deref(),
                Some("redis-profile")
            );
            assert_eq!(rt.state.kv_lease_generation(), Some(17));
            assert!(has_key(&rt, "connections-home-hero"));
            assert!(has_key(&rt, "conn-open-redis-profile"));
            assert!(!has_key(&rt, "native-kv-overview-page"));
            assert!(!has_key(&rt, "fixture-connection-home"));
        }
    }
}
