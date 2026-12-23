//! Local opt-in admission candidate. Basic's dispatch is not yet routed here.
use super::{workflow_observation::observe_legacy_report, DEFAULT_DASHBOARD_ID};
use crate::startup_diagnostics_consent::ProfileAnchor;
use datazen_driver_api::{
    retained_report::{
        ReportNumber, ReportRow, ReportSelect, RetainedReportRead, SOURCE_NEEDS_INITIALIZATION,
    },
    ConnectionHandle, DriverError,
};
use datazen_ui_api::native_legacy_dashboard_report::{self as ui, RunError};
use std::path::Path;

/// Current mounted legacy renderer is intentionally only signed Bar. The
/// original automatically saved Line+no-axes default was rendered as Bar;
/// do not silently coerce any genuinely configured non-Bar visualization.
fn supported_chart_config(raw: Option<&str>) -> bool {
    use datazen::dashboard::domain::types::{ChartConfig, ChartType};
    let Some(raw) = raw else {
        return true;
    };
    let Ok(config) = serde_json::from_str::<ChartConfig>(raw) else {
        return false;
    };
    // Refuse unknown/presentation extras rather than ignore configuration.
    if serde_json::from_str::<serde_json::Value>(raw).ok() != serde_json::to_value(&config).ok() {
        return false;
    }
    let default = ChartConfig::default();
    config == default
        || config
            == ChartConfig {
                chart_type: ChartType::Bar,
                ..default.clone()
            }
        || config
            == ChartConfig {
                chart_type: ChartType::Bar,
                x_axis: Some("label".into()),
                y_axes: vec!["value".into()],
                ..default
            }
}

pub(super) fn allowed_widget(doc: &super::DashboardDocument, request: &ui::RunRequest) -> bool {
    if !doc
        .dashboards
        .iter()
        .any(|b| b.id == request.board_id && b.enabled)
        || doc
            .query_captures
            .iter()
            .any(|r| r.board_id == request.board_id && r.widget_id == request.widget_id)
        || doc
            .workflow_captures
            .iter()
            .any(|r| r.board_id == request.board_id && r.widget_id == request.widget_id)
        || doc
            .pending_query_reports
            .iter()
            .any(|r| r.board_id == request.board_id && r.widget_id == request.widget_id)
    {
        return false;
    }
    let mut links = doc
        .widgets
        .iter()
        .filter(|row| row.workflow_id == request.workflow_id);
    links.next().is_some_and(|widget| {
        widget.dashboard_id == request.board_id
            && widget.id == request.widget_id
            && widget.enabled
            && widget.view_mode == "chart"
            && widget.refresh_mode == "manual"
            && widget.refresh_sec.is_none()
            && widget.alert_json.is_none()
            && supported_chart_config(widget.chart_config_json.as_deref())
    }) && links.next().is_none()
}

impl super::FileDashboardStore {
    pub(crate) fn legacy_report_cached_shape(&self, request: &ui::RunRequest) -> bool {
        self.state
            .lock()
            .is_ok_and(|doc| Self::catalog_is_valid(&doc) && allowed_widget(&doc, request))
    }
}

pub(super) fn parse(sql: &str, namespace: &str) -> Option<ReportSelect> {
    if sql.len() > 4096 {
        return None;
    }
    let mut rest = sql.trim();
    rest = rest.strip_suffix(';').unwrap_or(rest).trim_end();
    if !take_keyword(&mut rest, "SELECT") {
        return None;
    }
    let (label, literal) = if rest.starts_with('\'') {
        (quoted(&mut rest, '\'')?, true)
    } else {
        (quoted(&mut rest, '"')?, false)
    };
    if !alias(&mut rest, "label") || !take_symbol(&mut rest, ",") {
        return None;
    }
    if literal {
        let split = rest.find(char::is_whitespace)?;
        let number = &rest[..split];
        if number.is_empty()
            || !number
                .bytes()
                .all(|b| b.is_ascii_digit() || b".+-eE".contains(&b))
        {
            return None;
        }
        let value = if let Ok(i) = number.parse::<i64>() {
            ReportNumber::Integer(i)
        } else if number.contains(['.', 'e', 'E']) {
            let n = number.parse::<f64>().ok()?;
            if !n.is_finite() {
                return None;
            }
            ReportNumber::Real(n)
        } else {
            return None;
        };
        rest = rest[split..].trim_start();
        if !alias(&mut rest, "value")
            || !rest.is_empty()
            || label.len() > 1024
            || label.as_bytes().contains(&0)
        {
            return None;
        }
        return Some(ReportSelect::Literal(ReportRow { label, value }));
    }
    let value = quoted(&mut rest, '"')?;
    if !alias(&mut rest, "value")
        || !take_keyword(&mut rest, "FROM")
        || !take_keyword(&mut rest, namespace)
        || !take_symbol(&mut rest, ".")
    {
        return None;
    }
    let table = quoted(&mut rest, '"')?;
    if !take_keyword(&mut rest, "ORDER")
        || !take_keyword(&mut rest, "BY")
        || !take_symbol(&mut rest, "1")
        || !take_symbol(&mut rest, ",")
        || !take_symbol(&mut rest, "2")
        || !take_keyword(&mut rest, "LIMIT")
    {
        return None;
    }
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let limit = rest.parse::<u16>().ok()?;
    if !(1..=256).contains(&limit)
        || [&table, &label, &value]
            .into_iter()
            .any(|s| s.is_empty() || s.len() > 255 || s.as_bytes().contains(&0))
    {
        return None;
    }
    Some(ReportSelect::Columns {
        table,
        label,
        value,
        limit,
    })
}

fn quoted(input: &mut &str, delimiter: char) -> Option<String> {
    let mut rest = input.strip_prefix(delimiter)?;
    let mut out = String::new();
    loop {
        let end = rest.find(delimiter)?;
        out.push_str(&rest[..end]);
        rest = &rest[end + delimiter.len_utf8()..];
        if let Some(after) = rest.strip_prefix(delimiter) {
            out.push(delimiter);
            rest = after;
        } else {
            *input = rest.trim_start();
            return Some(out);
        }
    }
}

fn alias(input: &mut &str, name: &str) -> bool {
    take_keyword(input, "AS") && take_keyword(input, name)
}
fn take_symbol(input: &mut &str, symbol: &str) -> bool {
    match input.strip_prefix(symbol) {
        Some(rest) => {
            *input = rest.trim_start();
            true
        }
        None => false,
    }
}
fn take_keyword(input: &mut &str, word: &str) -> bool {
    let Some(head) = input.get(..word.len()) else {
        return false;
    };
    let tail = &input[word.len()..];
    if !head.eq_ignore_ascii_case(word)
        || tail
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
    {
        return false;
    }
    *input = tail.trim_start();
    true
}

/// Non-cloneable exact source admission, prepared for one explicit request.
#[allow(dead_code)] // not exposed until new UI, legacy gating and stock proof
pub(crate) struct PreparedLegacyReport {
    request: ui::RunRequest,
    connection: String,
    namespace: String,
    source: super::workflow_observation::LegacyReportObservation,
    spent: bool,
    physical_read_proof: Option<Box<dyn RetainedReportRead>>,
}

#[allow(dead_code)]
pub(crate) fn prepare_selected(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    request: ui::RunRequest,
    connection: &str,
    database: &str,
    still_current: impl Fn() -> bool,
) -> Result<PreparedLegacyReport, RunError> {
    if request.generation == 0
        || request.board_id != DEFAULT_DASHBOARD_ID
        || uuid::Uuid::parse_str(&request.widget_id).is_err()
        || database.is_empty()
        || !still_current()
    {
        return Err(RunError::Unavailable);
    }
    let source = observe_legacy_report(anchor, data_dir, &request, connection, database)
        .map_err(|_| RunError::IdentityChanged)?;
    if !still_current() {
        return Err(RunError::IdentityChanged);
    }
    Ok(PreparedLegacyReport {
        request,
        connection: connection.to_owned(),
        namespace: database.to_owned(),
        source,
        spent: false,
        physical_read_proof: None,
    })
}

impl PreparedLegacyReport {
    pub(crate) fn receipt_is_current(&self, anchor: &ProfileAnchor, data_dir: &Path) -> bool {
        self.physical_read_proof
            .as_ref()
            .is_some_and(|proof| proof.still_current())
            && self.source_is_current(anchor, data_dir)
            && self
                .physical_read_proof
                .as_ref()
                .is_some_and(|proof| proof.still_current())
    }

    pub(crate) fn source_is_current(&self, anchor: &ProfileAnchor, data_dir: &Path) -> bool {
        observe_legacy_report(
            anchor,
            data_dir,
            &self.request,
            &self.connection,
            &self.namespace,
        )
        .is_ok_and(|next| next == self.source)
    }
}

/// Explicit job only. No automatic query or legacy fallback. The dispatcher
/// must capture its exact profile/session lease when preparing and provide
/// current-lease equality both here and before displaying the receipt.
#[allow(dead_code)]
pub(crate) async fn run_selected(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    admission: &mut PreparedLegacyReport,
    source: &dyn datazen_driver_api::retained_report::RetainedReportSource,
    handle: &ConnectionHandle,
    still_current: impl Fn() -> bool,
) -> Result<Vec<ui::ReportRow>, RunError> {
    if std::mem::replace(&mut admission.spent, true) {
        return Err(RunError::IdentityChanged);
    }
    let current = || still_current() && admission.source_is_current(anchor, data_dir);
    if !current() {
        return Err(RunError::IdentityChanged);
    }
    let port = source.open(handle).await.map_err(|err| match err {
        DriverError::PoolExhausted => RunError::Busy,
        DriverError::NotSupported(reason) if reason == SOURCE_NEEDS_INITIALIZATION => {
            RunError::SourceNeedsInitialization
        }
        _ => RunError::Unavailable,
    })?;
    if !current() {
        return Err(RunError::IdentityChanged);
    }
    let result = port.read(handle, &admission.source.plan).await;
    if !current() {
        return Err(RunError::IdentityChanged);
    }
    let rows = result.map_err(|err| match err {
        DriverError::PoolExhausted => RunError::Busy,
        DriverError::NotSupported(reason) if reason == SOURCE_NEEDS_INITIALIZATION => {
            RunError::SourceNeedsInitialization
        }
        _ => RunError::ReadFailed,
    })?;
    admission.physical_read_proof = Some(port);
    Ok(rows
        .into_iter()
        .map(|row| ui::ReportRow {
            label: row.label,
            value: match row.value {
                ReportNumber::Integer(n) => ui::ReportNumber::Integer(n),
                ReportNumber::Real(n) => ui::ReportNumber::Real(n),
            },
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_and_column_admission_without_rewriting_other_sql() {
        assert_eq!(
            parse("SELECT 'a''b' AS label, -1.25 AS value;", "main"),
            Some(ReportSelect::Literal(ReportRow {
                label: "a'b".into(),
                value: ReportNumber::Real(-1.25)
            }))
        );
        assert_eq!(
            parse(
                r#"select "name" as label, "total" as value from main."reports" order by 1,2 limit 8"#,
                "main"
            ),
            Some(ReportSelect::Columns {
                table: "reports".into(),
                label: "name".into(),
                value: "total".into(),
                limit: 8
            })
        );
        let non_default = r#"SELECT "name" AS label, "total" AS value FROM reporting."reports" ORDER BY 1,2 LIMIT 8"#;
        assert!(parse(non_default, "reporting").is_some());
        assert!(parse(non_default, "archive").is_none());
        for sql in [
            "SELECT 'a' AS label, 1 AS value; DELETE FROM other",
            "SELECT 'a' AS label, 1+2 AS value",
            "SELECT 'a' AS label, 1e3000 AS value",
            "SELECT 'a' AS label, 900000000000000000000 AS value",
            r#"SELECT "name" AS label, "total" AS value FROM temp."reports" ORDER BY 1,2 LIMIT 8"#,
            r#"SELECT "name" AS label, "total" AS value FROM main."reports" ORDER BY 1,2 LIMIT 257"#,
        ] {
            assert!(parse(sql, "main").is_none());
        }
    }
}

#[cfg(all(test, feature = "native-workflow-widget-run"))]
#[tokio::test]
async fn explicit_legacy_report_requires_exact_raw_recipe_and_current_lease() {
    use crate::startup_diagnostics_consent::DefaultProfile;
    use datazen::dashboard::application::create::hidden_sql_workflow;
    use std::{cell::Cell, fs, os::unix::fs::PermissionsExt};
    let scratch = tempfile::tempdir().unwrap();
    let base = scratch.path().canonicalize().unwrap();
    let data = base.join("datazen-native");
    fs::create_dir(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let connections = data.join("connections.json");
    fs::write(&connections, br#"{"connections":[]}"#).unwrap();
    fs::set_permissions(&connections, fs::Permissions::from_mode(0o600)).unwrap();
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let db = data.join("source.sqlite");
    fs::File::create(&db).unwrap();
    let mut cfg = crate::store::test_support::sqlite_config(
        "source-A",
        Some(db.to_string_lossy().into_owned()),
    );
    cfg.max_pool_size = 1;
    let driver = datazen_driver_sqlite::factory().create();
    let seed = driver.connect(&cfg).await.unwrap();
    driver
        .execute(&seed, "CREATE TABLE labels(name TEXT, total REAL)")
        .await
        .unwrap();
    driver
        .execute(&seed, "INSERT INTO labels VALUES ('chosen',-1.25)")
        .await
        .unwrap();
    // Stock writable connection sets WAL; the physical proof deliberately
    // refuses new or modified WAL/SHM events. This positive fixture is an
    // existing ordinary DELETE-journal file opened by the real stock driver
    // read-only below. Only this synthetic seed is changed.
    driver
        .query(&seed, "PRAGMA journal_mode=DELETE")
        .await
        .unwrap();
    let journal = driver.query(&seed, "PRAGMA journal_mode").await.unwrap();
    assert_eq!(
        journal.rows[0][0],
        Some(datazen_driver_api::Value::String("delete".into()))
    );
    driver.disconnect(seed).await.unwrap();
    let physical = fs::read(&db).unwrap();
    cfg.read_only = true;
    let handle = driver.connect(&cfg).await.unwrap();
    let source = driver.retain_report_source(&handle, "main").await.unwrap();

    let workflow = format!("dash-wf-{}", uuid::Uuid::new_v4());
    let widget = uuid::Uuid::new_v4().to_string();
    let request = ui::RunRequest {
        board_id: DEFAULT_DASHBOARD_ID.into(),
        widget_id: widget.clone(),
        workflow_id: workflow.clone(),
        generation: 7,
    };
    let recipe = hidden_sql_workflow(
        &workflow,
        "same title",
        "source-A",
        r#"SELECT "name" AS label, "total" AS value FROM main."labels" ORDER BY 1, 2 LIMIT 8"#,
    );
    assert_eq!(recipe.timeout_secs, Some(60));
    let stamp = "2026-01-01T00:00:00Z";
    let workflow_file = data.join("workflows.json");
    let saved=serde_json::to_vec(&serde_json::json!([{
        "id":workflow,"name":"same title","description":"Dashboard hidden query","visibility":"dashboardHidden",
        "definitionYaml":serde_yaml::to_string(&recipe).unwrap(),"createdAt":stamp,"updatedAt":stamp
    }])).unwrap();
    fs::write(&workflow_file, &saved).unwrap();
    fs::write(data.join("dashboards.json"),serde_json::to_vec(&serde_json::json!({
        "dashboards":[{"id":DEFAULT_DASHBOARD_ID,"name":"Fixture","createdAt":stamp,"updatedAt":stamp,
            "layoutCols":12,"layoutRowHeight":100,"enabled":true,"refreshPaused":false}],
        "widgets":[{"id":widget,"dashboardId":DEFAULT_DASHBOARD_ID,"title":"same title","workflowId":workflow,
            "chartConfigJson":serde_json::to_string(&datazen::dashboard::domain::types::ChartConfig::default()).unwrap(),
            "viewMode":"chart","layoutX":0,"layoutY":0,"layoutW":6,"layoutH":3,"refreshMode":"manual",
            "enabled":true,"sortOrder":0,"createdAt":stamp,"updatedAt":stamp}]
    })).unwrap()).unwrap();
    let epoch = Cell::new(7u64);
    let still = || epoch.get() == request.generation;
    let prepare = |connection: &str| {
        prepare_selected(&anchor, &data, request.clone(), connection, "main", still)
    };
    let run = |mut admission| {
        let (anchor, data, source, handle) = (&anchor, &data, source.as_ref(), &handle);
        async move { run_selected(anchor, data, &mut admission, source, handle, still).await }
    };
    assert!(matches!(prepare("wrong"), Err(RunError::IdentityChanged)));
    let wrong = ui::RunRequest {
        widget_id: uuid::Uuid::new_v4().to_string(),
        ..request.clone()
    };
    assert!(matches!(
        prepare_selected(&anchor, &data, wrong, "source-A", "main", still),
        Err(RunError::IdentityChanged)
    ));

    let obsolete = prepare("source-A").unwrap();
    let mut edited: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    edited[0]["definitionYaml"] = serde_yaml::to_string(&hidden_sql_workflow(
        &workflow,
        "same title",
        "source-A",
        "SELECT 'changed' AS label, 7 AS value",
    ))
    .unwrap()
    .into();
    fs::write(&workflow_file, serde_json::to_vec(&edited).unwrap()).unwrap();
    assert_eq!(run(obsolete).await, Err(RunError::IdentityChanged));
    fs::write(&workflow_file, &saved).unwrap();
    let stale = prepare("source-A").unwrap();
    epoch.set(8);
    assert_eq!(run(stale).await, Err(RunError::IdentityChanged));
    epoch.set(7);
    let valid = prepare("source-A").unwrap();
    // Pool return is asynchronous. Gate retry in the test before dispatch
    // only, never rerun a submitted report. Prime the currently linked lease.
    driver.query(&handle, "SELECT 1").await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let outcome = run(valid).await;
    assert_eq!(
        outcome,
        Ok(vec![ui::ReportRow {
            label: "chosen".into(),
            value: ui::ReportNumber::Real(-1.25)
        }])
    );
    assert_eq!(fs::read(&db).unwrap(), physical);
    assert_eq!(fs::read(&workflow_file).unwrap(), saved);
    assert!(!data.join("workflow-runs").exists());
    driver.disconnect(handle).await.unwrap();
}
