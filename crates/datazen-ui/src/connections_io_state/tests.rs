//! The new-connection form owns host and port separately; the wire draft
//! joins them. Per-engine snapshots carry the port draft along.

use super::*;
use datazen_ui_api::ConnectionProfile;

#[derive(Default)]
struct FormHost {
    advertises_export: bool,
    empty_catalog: bool,
}

datazen_ui_api::default_desktop_ports!(FormHost, except ExportPort);

impl datazen_ui_api::ports::ExportPort for FormHost {
    fn supports_settings_table_export(&self) -> bool {
        self.advertises_export
    }

    fn start_export(&mut self, _: &str, _: &str, _: &str, _: Option<&str>) -> Result<u64, String> {
        assert!(
            self.advertises_export,
            "Unsupported host must not start a job"
        );
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::ConnectionPort for FormHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn available_engines(&self) -> Vec<String> {
        if self.empty_catalog {
            Vec::new()
        } else {
            vec!["postgresql".into(), "sqlite".into()]
        }
    }

    // The live host asks its drivers; a file driver declares no port.
    fn default_connection_port(&self, engine: &str) -> Option<u16> {
        (engine == "postgresql").then_some(5432)
    }

    fn save_connection(&mut self, _: &datazen_ui_api::ConnectionDraft) -> Result<(), String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::ports::TablePort for FormHost {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }
}

impl datazen_ui_api::DesktopAdapter for FormHost {}

fn form_state() -> AppState {
    let mut state = AppState::default();
    state.desktop = Box::new(FormHost::default());
    state.open_connection_dialog();
    state
}

#[test]
fn a_new_form_seeds_host_and_port_separately() {
    let state = form_state();
    assert_eq!(state.connection_engine.text, DEFAULT_ENGINE);
    assert_eq!(state.connection_address.text, LOOPBACK);
    assert_eq!(state.connection_port.text, "5432");
}

#[test]
fn the_unsaved_draft_joins_its_port_into_the_address() {
    let mut state = form_state();
    state.connection_address = TextEdit::new(String::from("db.example.com"));
    state.connection_port = TextEdit::new(String::from(" 6543 "));
    let draft = state.connection_form_draft(DEFAULT_ENGINE.into());
    assert_eq!(draft.address, "db.example.com:6543");

    // An empty port leaves the host alone; the driver default applies.
    state.connection_port = TextEdit::new(String::new());
    assert_eq!(
        state.connection_form_draft(DEFAULT_ENGINE.into()).address,
        "db.example.com"
    );
}

#[test]
fn engine_switches_snapshot_the_separate_port_draft() {
    let mut state = form_state();
    state.connection_port = TextEdit::new(String::from("6543"));
    state.select_connection_form_engine("sqlite");
    // A file engine has no TCP endpoint: both fields start empty.
    assert_eq!(state.connection_address.text, "");
    assert_eq!(state.connection_port.text, "");
    state.select_connection_form_engine(DEFAULT_ENGINE);
    assert_eq!(state.connection_address.text, LOOPBACK);
    assert_eq!(
        state.connection_port.text, "6543",
        "returning to an engine restores its own port draft"
    );
}

#[test]
fn cleared_host_with_default_port_is_still_missing_and_ipv6_joins_once() {
    let mut state = form_state();
    assert_eq!(state.connection_port.text, "5432");
    state.connection_address = TextEdit::new("  ");
    let draft = state.connection_form_draft(DEFAULT_ENGINE.into());
    assert!(draft.address.is_empty());
    assert_eq!(draft.network_endpoint(), Err("address is required"));

    for host in ["::1", "[::1]"] {
        state.connection_address = TextEdit::new(host);
        let draft = state.connection_form_draft(DEFAULT_ENGINE.into());
        assert_eq!(draft.address, format!("{host}:5432"));
        assert_eq!(draft.network_endpoint(), Ok((host, Some(5432))));
    }
}

#[test]
fn hosted_export_without_capability_never_picks_or_starts_a_synthetic_job() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let mut state = AppState::without_demo_data();
            state.desktop = Box::new(FormHost::default());
            assert!(!state.settings_table_export_available()); // a nonempty registry is not capability
            state.desktop = Box::new(FormHost {
                empty_catalog: true,
                ..Default::default()
            });
            state.export_range = TextEdit::new("customers");
            assert!(!state.settings_table_export_available());
            let mut runtime = rune::Runtime::new(
                state,
                crate::view,
                (1440.0, 900.0),
                rune::Env::new(false, 1.0),
            );
            runtime.state.open_settings(Some("dataBrowsing"));
            runtime.frame(0.0);
            runtime.settle_all();
            runtime.frame(0.0);
            assert!(runtime.find("export-unavailable").is_some());
            assert!(runtime.find("export-start").is_none());
            assert!(runtime.file_dialog().is_none());
            // Even a late, otherwise valid destination cannot fall through to a
            // MemoryWorkspace job for a hosted session.
            runtime.state.export_answered(
                "customers".into(),
                "csv".into(),
                "customers".into(),
                Ok(Some("/picked/exports/customers.csv".into())),
            );
            assert!(runtime.state.export_job.is_none());
            assert!(runtime.state.export_snapshot.is_none());
            assert_eq!(
                runtime.state.export_error.as_deref(),
                Some(SETTINGS_EXPORT_UNAVAILABLE)
            );
            assert!(runtime.state.workspace.job_progress(1).is_none());
            let stale_demo_job = runtime
                .state
                .workspace
                .start_export("csv", "customers")
                .unwrap();
            assert!(runtime.state.job_progress(stale_demo_job).is_none());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn hosted_export_refusal_and_missing_progress_do_not_fall_back_to_memory() {
    let mut state = AppState::without_demo_data();
    state.desktop = Box::new(FormHost {
        advertises_export: true,
        ..Default::default()
    });
    assert!(state.settings_table_export_available());
    state.export_answered(
        "customers".into(),
        "csv".into(),
        "customers".into(),
        Ok(Some("/picked/exports/customers.csv".into())),
    );
    assert!(state.export_job.is_none());
    assert_eq!(
        state.export_error.as_deref(),
        Some(SETTINGS_EXPORT_UNAVAILABLE)
    );
    assert!(state.workspace.job_progress(1).is_none());
    let stale_demo_job = state.workspace.start_export("csv", "customers").unwrap();
    assert!(state.job_progress(stale_demo_job).is_none());
}

#[test]
fn explicit_demo_export_keeps_its_actual_memory_job() {
    let mut state = AppState::default();
    assert!(state.settings_table_export_available());
    state.export_answered(
        "customers".into(),
        "csv".into(),
        "customers".into(),
        Ok(Some("/picked/exports/customers.csv".into())),
    );
    let job = state
        .export_job
        .expect("explicit demo receives its memory job");
    assert!(state.export_error.is_none());
    assert_eq!(state.job_progress(job).unwrap().job, job);
}
