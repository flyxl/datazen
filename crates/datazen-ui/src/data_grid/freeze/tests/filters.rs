use super::*;
use crate::data_grid::filter_sql;

struct PreviewOnly(Rc<RefCell<Vec<AdapterJob>>>);

datazen_ui_api::default_desktop_ports!(PreviewOnly, except QueryPort);

impl datazen_ui_api::ports::ConnectionPort for PreviewOnly {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}

impl datazen_ui_api::ports::QueryPort for PreviewOnly {
    fn native_editor_profile(
        &self,
        engine: &str,
    ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
        crate::data_grid::tests::editor_profile(engine)
    }
}

impl datazen_ui_api::ports::TablePort for PreviewOnly {
    fn supports_native_table_transactions(&self) -> bool {
        true
    }

    fn supports_bound_table_read_preview(&self, _: &datazen_ui_api::NativeStructureTarget) -> bool {
        true
    }

    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("filter preview must not read rows")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("filter preview must not write")
    }
}

impl DesktopAdapter for PreviewOnly {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        // Accepting an editable page also probes the transaction state.
        if matches!(
            job,
            AdapterJob::TableTransaction {
                operation: datazen_ui_api::native_table_transaction::Operation::Refresh,
                ..
            }
        ) {
            return false;
        }
        assert!(matches!(
            job,
            AdapterJob::PreviewTableRead { .. } | AdapterJob::ReadBoundTable { .. }
        ));
        self.0.borrow_mut().push(job);
        true
    }
}

#[path = "bound_preview.rs"]
mod bound_preview;

fn filter_table() -> (AppState, Rc<RefCell<Vec<AdapterJob>>>) {
    let mut state = customer_table();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    state.desktop = Box::new(PreviewOnly(jobs.clone()));
    (state, jobs)
}

#[test]
fn raw_predicate_preview_enqueues_metadata_only_and_keeps_real_read_generation() {
    assert_raw_preview(|rt| click(rt, "raw-where-preview"));
}

#[test]
fn raw_predicate_enter_requests_preview_without_reading_the_table() {
    assert_raw_preview(|rt| {
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.0);
    });
}

fn assert_raw_preview(submit: impl FnOnce(&mut rune::Runtime<AppState>)) {
    use datazen_ui_api::{
        AdapterDelivery, NativeAppliedTablePlan, NativeTablePage, NativeTablePlanCount,
        NativeTableRowCount,
    };
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    let (mut s, jobs) = filter_table();
    let generation = s.read_generation;
    s.deliver_host_job(AdapterDelivery::NativeTablePage {
        generation,
        page: Ok(NativeTablePage {
            page: TablePage {
                table: "customers".into(),
                columns: vec!["id".into()],
                rows: vec![vec!["1".into()]],
                page: 0,
                page_size: 25,
                total_rows: 1,
                sort: None,
                filter: None,
                primary_key: vec!["id".into()],
                read_only: None,
            },
            row_count: NativeTableRowCount::Exact(1),
            primitive_identity_proven: false,
            bounded_offset: false,
            applied_plan: Some(NativeAppliedTablePlan {
                data_sql: "SELECT id FROM customers".into(),
                count_sql: None,
                exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                count_kind: NativeTablePlanCount::Exact,
            }),
            column_types: vec![],
            cell_copy_kinds: vec![],
        }),
    });
    let mut rt = Runtime::new(
        s,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, "table-filter-toggle");
    click(&mut rt, "filter-mode-rawSql");
    click(&mut rt, "raw-where-input");
    rt.key(KeyEvent {
        key: Key::Text("id >= 2".into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(jobs.borrow().is_empty(), "typing enqueues no host work");
    submit(&mut rt);
    assert!(matches!(&jobs.borrow()[..], [AdapterJob::PreviewTableRead {
        raw_preview: Some(raw), filter: None, structured, ..
    }] if raw == "id >= 2" && structured.is_empty()));
    assert_eq!(rt.state.read_generation, generation);
    assert!(rt.state.table_loading.is_none() && rt.state.effective_structured_filter().is_empty());
    assert!(rt.find("filter-sql-preview-loading").is_some());
}

#[test]
fn filter_any_column_typing_and_mode_switch_do_not_enqueue_a_table_read() {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    let (s, jobs) = filter_table();
    let generation = s.read_generation;
    let mut rt = Runtime::new(
        s,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, "table-filter-toggle");
    click(&mut rt, "filter-mode-anyColumn");
    click(&mut rt, "any-column-input");
    rt.key(KeyEvent {
        key: Key::Text("a%_b".into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.grid.filter_editor_host.any_column_edit.text,
        "a%_b"
    );
    click(&mut rt, "filter-mode-structured");
    assert!(rt.state.effective_structured_filter().is_empty());
    assert_eq!(rt.state.read_generation, generation);
    assert!(rt.state.table_loading.is_none());
    assert!(
        jobs.borrow().is_empty(),
        "draft changes do not request a preview"
    );
}

#[test]
fn filter_global_and_explicit_draft_changes_do_not_enqueue_a_table_read() {
    use datazen_ui_api::{
        FilterCondition,
        FilterConnector::{And, Or},
        FilterOperator,
    };
    use rune::{Env, Runtime};

    let (mut s, jobs) = filter_table();
    s.structured_logic = Or;
    s.structured_filter = ["1", "2", "3"]
        .into_iter()
        .map(|value| FilterCondition {
            column: "id".into(),
            operator: FilterOperator::Contains,
            value: Some(value.into()),
            connector: None,
        })
        .collect();
    let original = s.effective_structured_filter();
    let generation = s.read_generation;
    let mut rt = Runtime::new(
        s,
        crate::view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, "table-filter-toggle");
    click(&mut rt, "filter-logic-and");
    assert_eq!(rt.state.grid.filter_draft_logic, And);
    click(&mut rt, "filter-condition-and-0"); // selecting inherited AND makes it explicit
    assert_eq!(rt.state.grid.filter_extra[0].connector, Some(And));
    assert_eq!(rt.state.grid.filter_extra[1].connector, None);
    // Reset takes Add's former position. Inspect the actual pointer target
    // once the new controls have been laid out.
    let reset = "filter-connector-reset";
    let (x, y) = rt.find(reset).expect("explicit logic offers a reset");
    let hit = rt.element_at_with(x, y, rune::Pick::new().interactive(true));
    assert_eq!(
        hit.as_ref().and_then(|el| el.key()),
        Some(reset),
        "expected a clickable reset at {:?}, hit {hit:?}",
        rt.presented(reset)
    );
    click(&mut rt, reset);
    assert!(rt
        .state
        .grid
        .filter_extra
        .iter()
        .all(|r| r.connector.is_none()));
    assert_eq!(rt.state.grid.filter_draft_logic, And);
    assert_eq!(rt.state.structured_logic, Or);
    assert_eq!(rt.state.effective_structured_filter(), original);
    assert_eq!(
        rt.state.read_generation, generation,
        "draft actions cannot enqueue a page read"
    );
    assert!(rt.state.table_loading.is_none());
    assert!(
        jobs.borrow().is_empty(),
        "draft changes do not request a preview"
    );
}

#[test]
fn filter_sql_uses_only_an_accepted_owned_read_through_the_mounted_table() {
    use datazen_ui_api::{
        AdapterDelivery, NativeAppliedTablePlan, NativeTablePage, NativeTablePlanCount,
        NativeTableRowCount,
    };
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    fn deliver(s: &mut AppState, value: Option<&str>, data_sql: &str) {
        let filter = value.map(|v| ColumnFilter {
            column: "id".into(),
            contains: v.into(),
        });
        s.filter = filter.clone();
        s.read_generation += 1;
        s.deliver_host_job(AdapterDelivery::NativeTablePage {
            generation: s.read_generation,
            page: Ok(NativeTablePage {
                page: TablePage {
                    table: "customers".into(),
                    columns: vec!["id".into()],
                    rows: vec![vec!["1".into()]],
                    page: 0,
                    page_size: 25,
                    total_rows: 1,
                    sort: None,
                    filter,
                    primary_key: vec!["id".into()],
                    read_only: None,
                },
                row_count: NativeTableRowCount::Exact(1),
                primitive_identity_proven: false,
                bounded_offset: false,
                applied_plan: Some(NativeAppliedTablePlan {
                    data_sql: data_sql.into(),
                    count_sql: None,
                    exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                    count_kind: NativeTablePlanCount::Exact,
                }),
                column_types: vec![],
                cell_copy_kinds: vec![],
            }),
        });
    }
    fn visible_rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .rect
    }
    for (dark, size) in [(false, (1440.0, 900.0)), (true, (960.0, 640.0))] {
        let (mut s, _) = filter_table();
        let unfiltered = "SELECT id FROM customers LIMIT 25";
        let a = "SELECT id FROM customers WHERE id LIKE '%甲%'";
        let b = "SELECT id FROM customers WHERE id LIKE '%乙%'";
        deliver(&mut s, None, unfiltered);
        let mut rt = Runtime::new(
            s,
            crate::view,
            size,
            Env {
                system_dark: dark,
                scale: 1.0,
            },
        );
        let clip = rune::clipboard::memory();
        rt.use_clipboard(&clip);
        rt.frame(0.0);
        assert!(
            rt.find("filter-preview-sql").is_none(),
            "manual editor starts collapsed"
        );
        click(&mut rt, "table-filter-toggle");
        for (filter, sql) in [(None, unfiltered), (Some("甲"), a), (Some("乙"), b)] {
            if filter.is_some() {
                deliver(&mut rt.state, filter, sql);
            }
            // A pending text edit must not leak into the accepted SQL.
            rt.state.grid.filter_first.value.text = "未提交".into();
            rt.invalidate();
            rt.frame(0.0);
            click(&mut rt, "filter-preview-sql");
            let [x, y, w, h] = visible_rect(&rt, "filter-sql-preview-loading-region");
            let [tx, ty, tw, th] = visible_rect(&rt, "filter-sql-preview-loading");
            let [body_x, _, body_w, _] = visible_rect(&rt, "filter-sql-preview-statements");
            assert!(w > 300.0 && (x - body_x).abs() <= 1.0 && (w - body_w).abs() <= 1.0);
            assert!(
                (x + w / 2.0 - (tx + tw / 2.0)).abs() <= 1.0,
                "centered pending text"
            );
            assert!(
                ty - y >= 31.0 && y + h - (ty + th) >= 31.0,
                "32px above and below"
            );
            let before = clip.text();
            click(&mut rt, "filter-sql-preview-copy");
            assert_eq!(clip.text(), before, "pending Copy cannot change clipboard");
            let epoch = rt.state.filter_sql_request_id;
            rt.state
                .deliver_host_job(AdapterDelivery::TableReadPreview {
                    epoch: epoch - 1,
                    result: Err("stale result".into()),
                });
            assert!(rt.state.grid.filter_sql_result.is_none());
            rt.state
                .deliver_host_job(AdapterDelivery::TableReadPreview {
                    epoch,
                    result: Ok(NativeAppliedTablePlan {
                        data_sql: sql.into(),
                        count_sql: None,
                        exact_count_sql: "SELECT COUNT(*) FROM customers".into(),
                        count_kind: NativeTablePlanCount::Exact,
                    }),
                });
            rt.invalidate();
            rt.frame(0.0);
            assert!(rt.elements().iter().all(
                |e| e.exiting || e.key.as_deref() != Some("filter-sql-preview-loading-region")
            ));
            assert!(rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("filter-sql-preview-data-text")
                    && e.text.as_deref() == Some(sql)));
            click(&mut rt, "filter-sql-preview-copy");
            let expected = format!(
                "-- {}\n{sql}\n\n-- {}\nSELECT COUNT(*) FROM customers",
                t("filter.previewSqlData"),
                t("filter.previewSqlExactCount")
            );
            assert_eq!(
                clip.text().as_deref().map(String::as_str),
                Some(expected.as_str())
            );
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.settle_all();
            rt.frame(0.0);
            assert!(!filter_sql::blocks_grid_keys(&rt.state));
            assert!(rt.elements().iter().any(|e| !e.exiting
                && e.focused
                && e.key.as_deref() == Some("filter-preview-sql")));
        }
        click(&mut rt, "filter-preview-sql");
        let epoch = rt.state.filter_sql_request_id;
        rt.state
            .deliver_host_job(AdapterDelivery::TableReadPreview {
                epoch,
                result: Err("synthetic schema unavailable".into()),
            });
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("filter-sql-preview-error").is_some());
        assert!(rt
            .elements()
            .iter()
            .all(|e| e.exiting || e.key.as_deref() != Some("filter-sql-preview-loading-region")));
        let before = clip.text();
        click(&mut rt, "filter-sql-preview-copy");
        assert_eq!(clip.text(), before, "failed Copy cannot change clipboard");
        rt.state.read_generation += 1; // a sort/page reload superseded this snapshot
        assert!(filter_sql::retire_stale(&mut rt.state, 0.0));
        rt.invalidate();
        rt.frame(0.0);
        click(&mut rt, "filter-preview-sql");
        assert!(!filter_sql::blocks_grid_keys(&rt.state));
        assert!(rt.state.grid.filter_sql_menu.is_none());
    }
}

// T540's old isolated toolbar scene has no production caller. Its active,
// seed/close/loading, geometry and capability assertions live here on the
// real AppState. The actual quick-input submit/clear/error-recovery/blur
// assertions are in e2e/rune/table_quick_filter.py, and genuine saved/AI
// entries are exercised in e2e/rune/table_toolbar_light.py.
#[test]
fn mounted_table_manual_toggle_keeps_seed_draft_and_loading_guards() {
    use rune::{Env, Runtime};
    for size in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [false, true] {
            let (state, jobs) = filter_table();
            let generation = state.read_generation;
            let mut rt = Runtime::new(
                state,
                crate::view,
                size,
                Env {
                    system_dark: dark,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            let element = |rt: &Runtime<AppState>, key: &str| {
                rt.elements()
                    .into_iter()
                    .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("missing real control {key}"))
            };
            for key in ["table-filter-toggle", "table-quick-filter"] {
                let [x, y, w, h] = element(&rt, key).rect;
                assert!(
                    x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
                    "real {key} inside {size:?} dark={dark}"
                );
            }
            // The adapter lacks the actual toolbar capability. No placeholder
            // caption or icon may simulate saved views or the AI action.
            assert!(rt.find("named-view-trigger").is_none());
            assert!(rt.find("smart-filter-toggle").is_none());
            assert!(rt.find("table-quick-filter-error").is_none());
            assert_eq!(element(&rt, "table-filter-toggle").expanded, Some(false));
            // The default Grid already contains an empty draft slot. The real
            // panel has not acquired it yet, and must not show an active row.
            // Opening adopts a fresh draft for the exact selected grid owner.
            assert!(rt.state.grid.filter_draft_owner.is_none());
            assert!(rt.find("filter-body").is_none());
            assert!(rt.state.effective_structured_filter().is_empty());
            let owner = filter_sql::panel_owner(&rt.state).expect("real grid owner");
            click(&mut rt, "table-filter-toggle");
            assert_eq!(element(&rt, "table-filter-toggle").expanded, Some(true));
            assert_eq!(rt.state.grid.filter_draft_owner, Some(owner));
            assert!(rt.state.grid.filter_first_present);
            assert_eq!(rt.state.grid.filter_editing, Some(0));
            assert_eq!(rt.state.grid.filter_first.column, 0);
            assert_eq!(rt.state.grid.column_name(0), Some("id"));
            assert!(rt.state.grid.filter_extra.is_empty());
            // The actual draft owner is preserved across a close and reopen.
            rt.state.grid.filter_first.value = rune::TextEdit::new("draft retained");
            click(&mut rt, "table-filter-toggle");
            assert_eq!(element(&rt, "table-filter-toggle").expanded, Some(false));
            assert!(rt.find("filter-body").is_none());
            assert_eq!(rt.state.grid.filter_first.value.text, "draft retained");
            click(&mut rt, "table-filter-toggle");
            assert_eq!(rt.state.grid.filter_first.value.text, "draft retained");
            assert!(rt.state.grid.filter_extra.is_empty());
            assert!(rt.state.effective_structured_filter().is_empty());
            assert_eq!(rt.state.read_generation, generation);
            assert!(
                jobs.borrow().is_empty(),
                "opening, closing and editing a draft do not query rows"
            );

            // Hold a real UI read-in-flight state rather than a fake toolbar
            // VM's pending flag: neither the button nor the real input acts.
            rt.state.table_loading = Some(generation);
            rt.invalidate();
            rt.frame(0.0);
            assert!(element(&rt, "table-filter-toggle").disabled);
            assert!(element(&rt, "table-quick-filter").disabled);
            click(&mut rt, "table-filter-toggle");
            assert!(filter_sql::panel_open(&rt.state));
            assert_eq!(rt.state.grid.filter_first.value.text, "draft retained");
            assert!(jobs.borrow().is_empty());
        }
    }
}
