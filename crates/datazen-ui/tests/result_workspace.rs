use datazen_ui::test_support::{
    i18n::t, sql_editor::SqlEditor, view, AdapterDelivery, AdapterJob, AppState, ColumnFilter,
    ColumnSort, ConnectionProfile, DesktopAdapter, Env, NativeQueryPage, QueryExecutionStats,
    Runtime, TablePage, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
};
use rune::{ElementInfo, Key, KeyEvent, Mods};

struct QueryHost;

datazen_ui_api::default_desktop_ports!(QueryHost);

impl datazen_ui_api::ports::ConnectionPort for QueryHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for QueryHost {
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

impl DesktopAdapter for QueryHost {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        matches!(job, AdapterJob::RunQuery { .. })
    }
}

fn open_query(size: (f32, f32), dark: bool) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.connection.desktop_connection = Some("local".into());
    state.desktop = Box::new(QueryHost);
    state.open_query_tab("Results").unwrap();
    let mut rt = Runtime::new(
        state,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.on_key = Some(datazen_ui::app_key);
    rt
}

fn settled(rt: &mut Runtime<AppState>) {
    rt.invalidate();
    rt.settle_all();
    rt.frame(0.0);
}

fn tap(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("visible {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settled(rt);
}

fn result(
    rt: &mut Runtime<AppState>,
    sql: &str,
    reply: Result<NativeQueryPage, String>,
    stats: Option<QueryExecutionStats>,
) {
    rt.state.query.active_editor.sql = SqlEditor::from_doc(sql);
    settled(rt);
    tap(rt, "sql-run");
    let generation = rt
        .state
        .query.query_loading
        .expect("Run accepted by the query port");
    assert_eq!(generation, rt.state.query.query_generation);
    rt.state.deliver_host_job(AdapterDelivery::QueryPage {
        generation,
        page: reply,
        execution_stats: stats,
        artifact: None,
        published: None,
        native_block_reason: None,
    });
    settled(rt);
    assert_eq!(rt.state.query.query_loading, None);
}

fn page(columns: &[(&str, &str)], rows: &[&[&str]]) -> NativeQueryPage {
    NativeQueryPage {
        page: TablePage {
            table: "result".into(),
            columns: columns.iter().map(|(name, _)| (*name).into()).collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(|value| (*value).into()).collect())
                .collect(),
            page: 0,
            page_size: (rows.len() as u32).max(1),
            total_rows: rows.len() as u32,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: None,
        },
        column_types: columns.iter().map(|(_, kind)| (*kind).into()).collect(),
        null_cells: Vec::new(),
    }
}

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|entry| !entry.exiting && entry.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("mounted {key}"))
}

fn text_within(rt: &Runtime<AppState>, key: &str, expected: &str) {
    let path = element(rt, key).path;
    let prefix = format!("{path}/");
    let actual: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|entry| {
            (!entry.exiting && (entry.path == path || entry.path.starts_with(&prefix)))
                .then_some(entry.text)
                .flatten()
        })
        .collect();
    assert!(
        actual.iter().any(|value| value == expected),
        "{expected:?} within {key}, got {actual:?}"
    );
}

fn match_count(rt: &Runtime<AppState>, matched: u32, total: u32) {
    let expected = t("resultFind.matchCount")
        .replace("{matched}", &matched.to_string())
        .replace("{total}", &total.to_string());
    text_within(rt, "result-find-count", &expected);
}

fn fits(rt: &Runtime<AppState>, key: &str, size: (f32, f32)) {
    let [x, y, width, height] = element(rt, key).visible;
    assert!(x >= 0.0 && y >= 0.0 && width > 0.0 && height > 0.0);
    assert!(
        x + width <= size.0 + 0.5 && y + height <= size.1 + 0.5,
        "{key}: {x}, {y}, {width}, {height}"
    );
}

#[test]
fn computed_values_do_not_display_a_null_type_placeholder() {
    let mut rt = open_query((1200.0, 780.0), true);
    let reply = page(&[("total", "NULL"), ("id", "INTEGER")], &[&["7920", "1"]]);
    result(
        &mut rt,
        "SELECT SUM(amount) AS total, 1 AS id FROM orders",
        Ok(reply),
        None,
    );
    text_within(&rt, "result-head-0", "total");
    assert!(rt.find("result-head-type-0").is_none());
    text_within(&rt, "result-cell-0-0", "7920");
    text_within(&rt, "result-head-type-1", "INTEGER");
}

#[test]
fn statement_header_typed_cells_and_read_only_affordances_use_the_live_grid() {
    let mut rt = open_query((1440.0, 900.0), true);
    let mut reply = page(
        &[("name", "TEXT"), ("value", "INTEGER"), ("missing", "TEXT")],
        &[&["Ada", "3", ""]],
    );
    reply.null_cells = vec![vec![false, false, true]];
    result(
        &mut rt,
        "SELECT name, value, missing FROM samples",
        Ok(reply),
        Some(QueryExecutionStats {
            affected_rows: None,
            elapsed_ms: 17,
            truncated_to: Some(1),
            native_chart_ready: false,
        }),
    );
    text_within(&rt, "result-head-type-1", "INTEGER");
    text_within(&rt, "result-cell-0-0", "Ada");
    text_within(&rt, "result-cell-0-1", "3");
    text_within(&rt, "result-cell-0-2", "NULL");
    text_within(
        &rt,
        "query-result-statement",
        "SELECT name, value, missing FROM samples",
    );
    text_within(
        &rt,
        "result-grid-readonly-reason",
        t("query.gridReadOnly.unknownOrigin"),
    );
    assert!(rt.find("result-truncated").is_some());
    assert!(rt.find("data-table-export").is_none());
    assert!(rt.find("result-grid").is_some());
}

#[test]
fn chart_controls_and_data_point_click_route_through_the_retained_query_result() {
    let mut rt = open_query((1440.0, 900.0), true);
    result(
        &mut rt,
        "SELECT name, score FROM samples",
        Ok(page(
            &[("name", "TEXT"), ("score", "INTEGER")],
            &[&["Ada", "3"], &["Lin", "7"]],
        )),
        None,
    );
    let selected = rt.state.query.active_editor.results.selected;
    let generation = rt.state.query.query_generation;
    assert!(element(&rt, "result-workspace-view-chart").focusable);
    tap(&mut rt, "result-workspace-view-chart");
    assert!(rt.find("result-chart").is_some());
    assert!(rt.find("result-grid").is_none());
    tap(&mut rt, "result-workspace-view-table");
    text_within(&rt, "result-cell-1-0", "Lin");
    tap(&mut rt, "result-workspace-view-chart");
    tap(&mut rt, "chart-type-bar");
    tap(&mut rt, "bar-chart-hit-1");
    text_within(&rt, "result-cell-1-0", "Lin");
    assert_eq!(rt.state.query.active_editor.results.grid.as_ref().unwrap().focus(), (1, 0));
    assert_eq!(rt.state.query.query_generation, generation);
    assert_eq!(rt.state.query.active_editor.results.selected, selected);
}

#[test]
fn chart_availability_uses_only_the_first_fifty_real_samples() {
    let mut rt = open_query((1440.0, 900.0), true);
    let mut rows = vec![&["1"][..]; 50];
    rows.push(&["not numeric"]);
    result(
        &mut rt,
        "SELECT sample FROM samples",
        Ok(page(&[("sample", "TEXT")], &rows)),
        None,
    );
    assert!(element(&rt, "result-workspace-view-chart").focusable);
    rows[49] = &["not numeric"];
    result(
        &mut rt,
        "SELECT other_sample FROM samples",
        Ok(page(&[("sample", "TEXT")], &rows)),
        None,
    );
    let chart = element(&rt, "result-workspace-view-chart");
    assert!(!chart.focusable);
    assert_eq!(chart.help.as_deref(), Some(t("chart.notChartableTooltip")));
    assert!(rt.find("result-grid").is_some());
}

#[test]
fn empty_error_and_command_results_fit_both_window_sizes_and_themes() {
    for size in [(960.0, 640.0), (1440.0, 900.0)] {
        for dark in [false, true] {
            let mut rt = open_query(size, dark);
            result(
                &mut rt,
                "SELECT id FROM samples WHERE 0",
                Ok(page(&[("id", "INTEGER")], &[])),
                None,
            );
            fits(&rt, "result-grid-empty", size);
            let chart = element(&rt, "result-workspace-view-chart");
            assert!(!chart.focusable);
            assert_eq!(chart.help.as_deref(), Some(t("chart.emptyResultTooltip")));

            result(
                &mut rt,
                "UPDATE samples SET value = 1",
                Ok(page(&[], &[])),
                Some(QueryExecutionStats {
                    affected_rows: Some(2),
                    elapsed_ms: 17,
                    truncated_to: None,
                    native_chart_ready: false,
                }),
            );
            fits(&rt, "execution-summary-card", size);
            text_within(
                &rt,
                "execution-summary-rows",
                &t("query.rowsAffectedCount").replace("{count}", "2"),
            );
            text_within(&rt, "execution-summary-elapsed", "17 ms");
            assert!(rt.find("result-grid").is_none());

            result(
                &mut rt,
                "SELECT missing FROM samples",
                Err("the statement failed: SqlError".into()),
                None,
            );
            fits(&rt, "result-workspace-error", size);
            assert!(rt.find("query-copy-error").is_some());
            assert!(rt.find("result-grid").is_none());
        }
    }
}

#[test]
fn find_filters_the_mounted_grid_by_column_case_and_operator() {
    let mut rt = open_query((1440.0, 900.0), false);
    let mut reply = page(
        &[("name", "TEXT"), ("note", "TEXT")],
        &[
            &["Needle", "other"],
            &["beta", "needle tail"],
            &["gamma", ""],
        ],
    );
    reply.null_cells = vec![vec![false; 2], vec![false; 2], vec![false, true]];
    result(&mut rt, "SELECT name, note FROM samples", Ok(reply), None);
    let generation = rt.state.query.query_generation;
    tap(&mut rt, "result-find-toggle");
    rt.key(KeyEvent {
        key: Key::Text("Needle".into()),
        mods: Mods::default(),
    });
    settled(&mut rt);
    match_count(&rt, 2, 3);
    tap(&mut rt, "result-find-match-case");
    match_count(&rt, 1, 3);
    tap(&mut rt, "result-find-column");
    tap(&mut rt, "result-find-column-option-note");
    match_count(&rt, 0, 3);
    assert!(rt.find("result-find-no-matches").is_some());
    tap(&mut rt, "result-find-match-case");
    text_within(&rt, "result-cell-0-0", "beta");
    tap(&mut rt, "result-find-operator");
    tap(&mut rt, "result-find-operator-option-notContains");
    text_within(&rt, "result-cell-0-0", "Needle");
    text_within(&rt, "result-cell-1-0", "gamma");
    text_within(&rt, "result-cell-1-1", "NULL");
    tap(&mut rt, "result-find-column");
    tap(&mut rt, "result-find-column-option-any");
    match_count(&rt, 1, 3);
    text_within(&rt, "result-cell-0-0", "gamma");

    tap(&mut rt, "result-find-column");
    tap(&mut rt, "result-find-column-option-note");
    tap(&mut rt, "result-find-operator");
    tap(&mut rt, "result-find-operator-option-prefix");
    text_within(&rt, "result-cell-0-0", "beta");
    tap(&mut rt, "result-find-operator");
    tap(&mut rt, "result-find-operator-option-suffix");
    match_count(&rt, 0, 3);

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settled(&mut rt);
    assert!(rt.find("result-find-bar").is_none());
    text_within(&rt, "result-cell-1-0", "beta");
    assert_eq!(rt.state.query.query_generation, generation);
}

#[test]
fn failed_query_shows_numbered_partial_exports_and_requires_confirmation() {
    let mut rt = open_query((960.0, 640.0), true);
    rt.state.query.active_editor.sql = SqlEditor::from_doc("SELECT 42;");
    settled(&mut rt);
    tap(&mut rt, "sql-run");
    let generation = rt.state.query.query_loading.unwrap();
    rt.state.deliver_host_job(AdapterDelivery::QueryPage {
        generation,
        page: Err("the statement failed: SqlError".into()),
        execution_stats: None,
        artifact: None,
        published: Some(datazen_ui_api::NativePublishedQueryResults {
            execution_id: "failed-run".into(),
            artifact_ids: vec!["first".into(), "second".into()],
            truncated: true,
        }),
        native_block_reason: None,
    });
    settled(&mut rt);
    assert!(rt.find("query-artifact-export-partial").is_some());
    assert!(rt.find("query-artifact-export-button-0").is_some());
    tap(&mut rt, "query-artifact-export-button-1");
    assert!(rt.resolve_file_dialog(None).is_err());
    tap(&mut rt, "confirm-dialog-cancel");
    assert!(rt.resolve_file_dialog(None).is_err());

    tap(&mut rt, "query-artifact-export-button-0");
    tap(&mut rt, "confirm-dialog-ok");
    rt.resolve_file_dialog(None).unwrap();
    settled(&mut rt);
    assert!(rt.find("query-artifact-export-saving").is_none());
    assert!(rt.find("query-artifact-export-error").is_none());
}
