use super::*;
use datazen_ui_api::{
    AdapterDelivery, NativeAppliedTablePlan, NativeStructureTarget, NativeTablePage,
    NativeTablePlanCount, NativeTableRowCount,
};
use rune::{Env, Runtime};

fn fixture() -> (
    Runtime<AppState>,
    Rc<RefCell<Vec<AdapterJob>>>,
    NativeStructureTarget,
) {
    fixture_with_view(false)
}

fn fixture_with_view(
    view: bool,
) -> (
    Runtime<AppState>,
    Rc<RefCell<Vec<AdapterJob>>>,
    NativeStructureTarget,
) {
    let (mut state, jobs) = filter_table();
    if view {
        let schema = &mut state.connection.desktop_catalog.as_mut().unwrap().databases[0].schemas[0];
        assert_eq!(schema.tables, ["customers"]);
        schema.views = std::mem::take(&mut schema.tables);
    }
    let target = NativeStructureTarget {
        connection: "profile".into(),
        session: 10,
        database: "fixture".into(),
        schema: "main".into(),
        table: "customers".into(),
    };
    let tab = state.tabs.selected().unwrap().id;
    state.table.bound_table_tabs.insert(tab, target.clone());
    state.table.active.filter = Some(ColumnFilter {
        column: "first name".into(),
        contains: "Ana".into(),
    });
    assert!(state.request_bound_table(target.clone(), 0));
    (
        Runtime::new(
            state,
            crate::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        ),
        jobs,
        target,
    )
}

fn page(target: &NativeStructureTarget, filter: Option<ColumnFilter>) -> NativeTablePage {
    NativeTablePage {
        page: TablePage {
            table: target.table.clone(),
            columns: vec!["first name".into()],
            rows: vec![vec!["Ana".into()]],
            page: 0,
            page_size: 25,
            total_rows: 1,
            sort: None,
            filter,
            primary_key: vec![],
            read_only: Some("Bound read only".into()),
        },
        applied_plan: None,
        column_types: vec![],
        cell_copy_kinds: vec![],
        primitive_identity_proven: false,
        row_count: NativeTableRowCount::Exact(1),
        bounded_offset: true,
    }
}

fn deliver(rt: &mut Runtime<AppState>, target: &NativeStructureTarget, matching: bool) {
    rt.state.deliver_host_job(AdapterDelivery::BoundTable {
        generation: rt.state.table.read_generation,
        target: target.clone(),
        result: Ok(page(
            target,
            if matching {
                rt.state.table.active.filter.clone()
            } else {
                None
            },
        )),
    });
    rt.frame(0.0);
}

#[test]
fn exact_bound_preview_uses_only_the_accepted_read_and_discards_a_retired_reply() {
    let (mut rt, jobs, target) = fixture();
    rt.frame(0.0);
    assert!(rt.state.bound_preview_plan().is_none());
    deliver(&mut rt, &target, true);
    assert!(rt.state.bound_preview_plan().is_some());
    assert!(rt.find("filter-mode-rawSql").is_none());
    rt.try_click("filter-preview-sql").unwrap();
    rt.settle_all();
    rt.frame(0.0);
    let epoch = match &jobs.borrow()[..] {
        [AdapterJob::ReadBoundTable { generation, .. }, AdapterJob::PreviewTableRead {
            epoch,
            bound: Some(owner),
            table,
            page: 0,
            page_size: 25,
            sort: None,
            filter: Some(filter),
            structured,
            raw_preview: None,
        }] => {
            assert_eq!(generation, &rt.state.table.read_generation);
            assert_eq!(owner, &target);
            assert_eq!(table, "customers");
            assert_eq!(filter.contains, "Ana");
            assert!(structured.is_empty());
            *epoch
        }
        unexpected => panic!("unexpected jobs: {unexpected:?}"),
    };
    assert!(rt.find("filter-sql-preview-loading").is_some());
    rt.state.next_read_generation();
    rt.state
        .deliver_host_job(AdapterDelivery::TableReadPreview {
            epoch,
            result: Ok(NativeAppliedTablePlan {
                data_sql: "old".into(),
                count_sql: None,
                exact_count_sql: "old".into(),
                count_kind: NativeTablePlanCount::Exact,
            }),
        });
    rt.frame(0.0);
    assert!(rt.state.table.active.grid.filter_sql_result.is_none());
    assert!(rt.state.bound_preview_plan().is_none());
}

#[test]
fn wrong_page_filters_and_same_name_other_namespace_never_offer_a_live_preview() {
    let (mut rt, jobs, target) = fixture();
    deliver(&mut rt, &target, false);
    assert!(rt.state.bound_preview_plan().is_none());
    click(&mut rt, "filter-preview-sql");
    assert_eq!(jobs.borrow().len(), 1);
    assert!(rt.state.request_bound_table(target.clone(), 0));
    deliver(&mut rt, &target, true);
    assert!(rt.state.bound_preview_plan().is_some());
    let tab = rt.state.tabs.selected().unwrap().id;
    rt.state.table.bound_table_tabs.insert(
        tab,
        NativeStructureTarget {
            schema: "same_name_decoy".into(),
            ..target
        },
    );
    assert!(rt.state.bound_preview_plan().is_none());
    rt.frame(0.0);
    click(&mut rt, "filter-preview-sql");
    assert_eq!(jobs.borrow().len(), 2);
}

fn mounted_bound_view_filter() -> (
    Runtime<AppState>,
    Rc<RefCell<Vec<AdapterJob>>>,
    NativeStructureTarget,
    (u32, u32),
) {
    let (mut rt, jobs, target) = fixture_with_view(true);
    deliver(&mut rt, &target, true);
    assert!(rt.state.selected_bound_view());
    assert_eq!(rt.state.selected_bound_table(), Some(&target));
    assert!(rt.state.bound_preview_plan().is_some());
    click(&mut rt, "table-filter-toggle");
    let owner = filter_sql::panel_owner(&rt.state).expect("the accepted bound view owns the grid");
    assert!(filter_sql::panel_open(&rt.state));
    assert!(rt.find("filter-mode-structured").is_some());
    assert!(rt.find("filter-mode-anyColumn").is_some());
    assert!(rt.find("filter-mode-rawSql").is_none());
    click(&mut rt, "filter-chip-0-edit");
    assert_eq!(rt.state.table.active.grid.filter_editing, Some(0));
    assert!(rt.find("filter-condition-column-trigger").is_some());
    (rt, jobs, target, owner)
}

#[test]
fn bound_view_rejects_raw_mode_from_current_and_retired_owner_without_mutation() {
    use crate::components::filter_editor::FilterPanelMode;
    let (mut rt, jobs, target, owner) = mounted_bound_view_filter();
    click(&mut rt, "filter-condition-column-trigger");
    let picker = rt.state.table.active.grid.filter_picker;
    assert_eq!(picker, Some(filter_sql::Picker::Column(0)));
    rt.state.table.active.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new("id = 1");
    let generation = rt.state.table.read_generation;
    let request_id = rt.state.table.filter_sql_request_id;
    let applied = rt.state.table.active.filter.clone();
    let draft = filter_sql::draft(&rt.state);
    let job_count = jobs.borrow().len();

    let retired = (owner.0, owner.1.wrapping_add(1));
    for attempted_owner in [retired, owner] {
        filter_sql::set_mode(&mut rt.state, attempted_owner, FilterPanelMode::RawSql);
        assert_eq!(rt.state.table.active.grid.filter_mode, FilterPanelMode::Structured);
        assert_eq!(rt.state.table.active.grid.filter_picker, picker);
        assert_eq!(rt.state.table.active.grid.filter_editing, Some(0));
        assert_eq!(filter_sql::draft(&rt.state), draft);
        assert_eq!(rt.state.table.active.filter, applied);
        assert_eq!(rt.state.table.active.grid.filter_editor_host.raw_where_edit.text, "id = 1");
        assert_eq!(rt.state.table.read_generation, generation);
        assert_eq!(rt.state.table.filter_sql_request_id, request_id);
        assert_eq!(rt.state.selected_bound_table(), Some(&target));
        assert_eq!(jobs.borrow().len(), job_count);
    }
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("filter-mode-rawSql").is_none());
    assert!(rt.find("raw-where-preview").is_none());
    assert!(rt.find("filter-condition-column-trigger").is_some());
}

#[test]
fn stale_raw_mode_on_bound_view_renders_the_actual_structured_owner_and_never_previews() {
    use crate::components::filter_editor::FilterPanelMode;
    let (mut rt, jobs, target, owner) = mounted_bound_view_filter();
    rt.state.table.active.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new("id = 1");
    let generation = rt.state.table.read_generation;
    let request_id = rt.state.table.filter_sql_request_id;
    let applied = rt.state.table.active.filter.clone();
    let draft = filter_sql::draft(&rt.state);
    let job_count = jobs.borrow().len();

    rt.state.table.active.grid.filter_mode = FilterPanelMode::RawSql;
    filter_sql::preview_raw(
        &mut rt.state,
        owner,
        "id = 1".to_owned(),
        filter_sql::PreviewOpener::RawButton,
    );
    assert_eq!(jobs.borrow().len(), job_count);
    assert_eq!(rt.state.table.filter_sql_request_id, request_id);
    assert!(rt.state.table.active.grid.filter_sql_menu.is_none());

    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("filter-mode-rawSql").is_none());
    assert!(rt.find("raw-where-preview").is_none());
    assert!(rt.find("filter-condition-column-trigger").is_some());
    assert_eq!(rt.state.table.active.grid.filter_editing, Some(0));

    rt.state.table.active.grid.filter_mode = FilterPanelMode::RawSql;
    assert!(filter_sql::retire_stale(&mut rt.state, 0.0));
    assert_eq!(rt.state.table.active.grid.filter_mode, FilterPanelMode::Structured);
    assert_eq!(rt.state.table.active.grid.filter_editor_host.raw_where_edit.text, "id = 1");
    assert_eq!(filter_sql::draft(&rt.state), draft);
    assert_eq!(rt.state.table.active.filter, applied);
    assert_eq!(rt.state.table.read_generation, generation);
    assert_eq!(rt.state.table.filter_sql_request_id, request_id);
    assert_eq!(rt.state.selected_bound_table(), Some(&target));
    assert_eq!(jobs.borrow().len(), job_count);

    rt.invalidate();
    rt.frame(0.0);
    click(&mut rt, "filter-preview-sql");
    assert_eq!(jobs.borrow().len(), job_count + 1);
    assert!(matches!(
        jobs.borrow().last(),
        Some(AdapterJob::PreviewTableRead { bound: Some(actual), raw_preview: None, .. })
            if actual == &target
    ));
}
