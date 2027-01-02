use datazen_ui_api::{
    native_database_transfer::{Applied, TransferJobDetails, TransferJobState, TransferProgress},
    ColumnFilter, ColumnSort, DesktopAdapter, TablePage,
};
use rune::{ChromeInsets, Cx, El, Env, Runtime};

use crate::{native_transfer_state::MigrationStep, state_def::AppState};

struct TransferGeometryAdapter;

datazen_ui_api::default_desktop_ports!(TransferGeometryAdapter, except TransferPort);

impl datazen_ui_api::ports::ConnectionPort for TransferGeometryAdapter {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for TransferGeometryAdapter {
    fn read_table_page(
        &mut self,
        _table: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("geometry fixture does not read tables".to_owned())
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        _edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err("geometry fixture does not write cells".to_owned())
    }
}

impl datazen_ui_api::ports::TransferPort for TransferGeometryAdapter {
    fn supports_native_database_transfer(&self) -> bool {
        true
    }
}

impl DesktopAdapter for TransferGeometryAdapter {}

fn failure_state() -> AppState {
    let progress = TransferProgress {
        read: 2,
        converted: 2,
        attempted: 0,
        committed: 0,
        unknown: 0,
    };
    let mut state = AppState::default();
    state.desktop = Box::new(TransferGeometryAdapter);
    state.tools.native_transfer.step = MigrationStep::Result;
    state.tools.native_transfer.database_transfer.applied = Some(Applied {
        tables: Vec::new(),
        rows_inserted: 0,
        cancelled: false,
        history_run_id: Some("geometry-history".to_owned()),
        progress: progress.clone(),
        job: Some(TransferJobDetails {
            job_id: "geometry-failed-job".to_owned(),
            state: TransferJobState::Failed,
            effect_outcome: "rolledBack".to_owned(),
            progress,
            commit_boundaries: Vec::new(),
            artifact_ids: Vec::new(),
            cancel_requested: false,
            replayed: false,
            error: Some(
                "target chunk write failed: Query failed: ERROR: rejected test row by constraint"
                    .to_owned(),
            ),
            recovery_verdict: Some("notExecuted".to_owned()),
            recovery_reason: Some("noCommittedWrites".to_owned()),
            recovery_resume_through: None,
            plan_id: Some("geometry-plan".to_owned()),
            plan_digest: Some("sha256:geometry".to_owned()),
            selection_revision: Some(1),
        }),
    });
    state
}

fn mounted(state: &AppState, cx: &mut Cx<AppState>) -> El {
    super::view(
        state,
        "data-transfer-window",
        Some([0.0, 0.0, 1000.0, 720.0]),
        ChromeInsets::default(),
        cx.system_dark(),
    )
}

fn rect(runtime: &Runtime<AppState>, key: &str) -> [f32; 4] {
    runtime
        .elements()
        .iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
        .rect
}

#[test]
fn native_failed_result_layout_is_measured_at_the_react_tauri_viewport() {
    let mut runtime = Runtime::new(
        failure_state(),
        mounted,
        (1000.0, 720.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);

    assert_eq!(
        rect(&runtime, "data-transfer-result"),
        [188.0, 121.0, 624.0, 296.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-verdict"),
        [188.0, 121.0, 624.0, 296.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-verdict-status"),
        [213.0, 146.0, 574.0, 24.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-cancel"),
        [213.0, 182.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-progress"),
        [213.0, 214.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-rows"),
        [213.0, 246.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-boundaries-empty"),
        [213.0, 278.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-recovery-verdict"),
        [213.0, 310.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-recovery-reason"),
        [213.0, 342.0, 574.0, 20.0]
    );
    assert_eq!(
        rect(&runtime, "data-transfer-job-error"),
        [213.0, 374.0, 574.0, 18.0]
    );
}
