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
    let (mut state, jobs) = filter_table();
    let target = NativeStructureTarget {
        connection: "profile".into(),
        session: 10,
        database: "fixture".into(),
        schema: "main".into(),
        table: "customers".into(),
    };
    let tab = state.tabs.selected().unwrap().id;
    state.bound_table_tabs.insert(tab, target.clone());
    state.filter = Some(ColumnFilter {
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
        generation: rt.state.read_generation,
        target: target.clone(),
        result: Ok(page(
            target,
            if matching {
                rt.state.filter.clone()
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
    // The read replaces the pending toolbar: settle the real presented
    // control and use Rune's visible hit point, not its old unclipped centre.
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
            assert_eq!(generation, &rt.state.read_generation);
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
    assert!(rt.state.grid.filter_sql_result.is_none());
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
    rt.state.bound_table_tabs.insert(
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
