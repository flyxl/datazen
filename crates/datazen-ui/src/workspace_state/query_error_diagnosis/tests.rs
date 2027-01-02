use super::*;
use crate::types::Section;
use datazen_ui_api::ConnectionProfile;

fn failed_query() -> (AppState, u32, u32) {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    let editor = state
        .open_query_tab("Failed query")
        .unwrap_or_else(|| panic!("query tab opens"));
    let target = NativeQueryDatabase {
        connection_id: "fixture-connection".into(),
        database: "datazen_e2e".into(),
    };
    state.connection.desktop_connection = Some(target.connection_id.clone());
    state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: target.connection_id.clone(),
        name: "Disposable PostgreSQL".into(),
        engine: "postgresql".into(),
        host: Some("127.0.0.1".into()),
    }]);
    state.query.query_database_targets.insert(editor, target.clone());
    let result = state.add_query_result_tab(None);
    state.query.active_editor.results.selected = Some(result);
    let tab = state
        .query.active_editor.results
        .tabs
        .iter_mut()
        .find(|tab| tab.id == result)
        .unwrap_or_else(|| panic!("result tab exists"));
    tab.executed_sql = "SELECT 'password=fixture-secret' FROM missing_table".into();
    tab.owner_editor_tab = Some(editor);
    tab.owner_target = Some(target);
    tab.error_key = Some("query.nativeStatementRejected");
    (state, editor, result)
}

#[test]
fn diagnosis_context_redacts_text_and_is_bound_to_the_selected_target() {
    let (state, _, result) = failed_query();
    let owner = state
        .query_error_owner(result)
        .expect("current failed query is owned");
    let request = NativeQueryDiagnosisRequest::for_failed_query(
        state.builtin_language(),
        owner.target,
        owner.database_type,
        owner.sql,
        owner.error,
    )
    .expect("selected target provides a valid diagnosis request");
    assert!(request.sql.contains("[REDACTED]"));
    assert!(!request.sql.contains("fixture-secret"));
    assert!(
        owner.sql.contains("fixture-secret"),
        "original SQL stays available for Retry"
    );
    assert_eq!(request.target.connection_id, "fixture-connection");
    assert_eq!(request.target.database, "datazen_e2e");
    assert_eq!(owner.database_type, "postgresql");
}

#[test]
fn stale_editor_cannot_reuse_a_failed_query_diagnosis_context() {
    let (mut state, _, result) = failed_query();
    state.open_query_tab("Different query");
    assert!(state.query_error_owner(result).is_none());
}

#[test]
fn stale_result_cannot_replace_the_active_editor_with_suggested_sql() {
    let (mut state, _, result) = failed_query();
    state.open_query_tab("Different query");
    state.apply_query_error_diagnosis_sql(result, "SELECT 2");
    assert_ne!(state.query.active_editor.sql.doc(), "SELECT 2");
}

#[derive(Default)]
struct ProfileProbe {
    reads: usize,
    configured: bool,
    unreadable: bool,
    requests: Vec<NativeQueryDiagnosisRequest>,
    cancelled: Vec<String>,
}

struct ProfileHost(std::rc::Rc<std::cell::RefCell<ProfileProbe>>);
datazen_ui_api::default_desktop_ports!(ProfileHost, except AiPort);

impl datazen_ui_api::ports::AiPort for ProfileHost {
    fn supports_native_ai_profiles(&self) -> bool {
        true
    }
    fn supports_native_query_diagnosis(&self) -> bool {
        true
    }

    fn read_native_ai_profiles(&self) -> datazen_ui_api::native_ai_profiles::NativeAiProfiles {
        use crate::views::ai::use_model_profile_draft::{default_safety_gate, SafetyPresetKey};
        use datazen_ui_api::{
            native_ai_profiles::NativeAiProfileError, AiModelProfile, AiProviderType,
            AiSettingsConfig,
        };
        let mut probe = self.0.borrow_mut();
        probe.reads += 1;
        if probe.unreadable {
            return Err(NativeAiProfileError::Unreadable);
        }
        Ok(AiSettingsConfig {
            active_profile_id: "fixture-profile".into(),
            profiles: if probe.configured {
                vec![AiModelProfile {
                    id: "fixture-profile".into(),
                    name: "Synthetic saved profile".into(),
                    provider_type: AiProviderType::OpenAi,
                    api_key: None,
                    endpoint: None,
                    model: "fixture".into(),
                    max_tokens: None,
                    extra: None,
                    safety_gate: default_safety_gate(SafetyPresetKey::CloudStrict),
                    is_default: Some(true),
                }]
            } else {
                Vec::new()
            },
            global_instructions: String::new(),
            prompt_templates: Vec::new(),
            memory: Default::default(),
            skills: None,
        })
    }

    fn begin_native_query_diagnosis(
        &mut self,
        request: NativeQueryDiagnosisRequest,
    ) -> Option<String> {
        self.0.borrow_mut().requests.push(request);
        Some("fixture-diagnosis".into())
    }

    fn cancel_native_query_diagnosis(&mut self, id: &str) {
        self.0.borrow_mut().cancelled.push(id.to_owned());
    }
}

impl datazen_ui_api::ports::ConnectionPort for ProfileHost {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}
impl datazen_ui_api::ports::TablePort for ProfileHost {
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
impl datazen_ui_api::DesktopAdapter for ProfileHost {}

#[test]
fn explicit_cold_diagnosis_refreshes_saved_profile_once_and_rejects_removed_or_stale_owners() {
    let (mut state, _, result) = failed_query();
    let probe = std::rc::Rc::new(std::cell::RefCell::new(ProfileProbe {
        configured: true,
        ..Default::default()
    }));
    state.desktop = Box::new(ProfileHost(probe.clone()));
    assert!(!state.ai.native_ai_profiles.configured());
    assert!(state.query_error_owner(result).unwrap().can_diagnose());
    assert_eq!(
        probe.borrow().reads,
        0,
        "availability does not read profiles"
    );
    state.open_query_error_diagnosis(result);
    assert!(state.query.query_error_diagnosis.panel.is_configured);
    assert!(state.query.query_error_diagnosis.panel.is_diagnosing);
    {
        let observed = probe.borrow();
        assert_eq!(observed.reads, 1);
        assert_eq!(observed.requests.len(), 1);
        assert_eq!(
            observed.requests[0].target.connection_id,
            "fixture-connection"
        );
        assert_eq!(observed.requests[0].target.database, "datazen_e2e");
        assert!(!observed.requests[0].sql.contains("fixture-secret"));
    }
    probe.borrow_mut().configured = false;
    state.start_query_error_diagnosis(result);
    assert!(!state.query.query_error_diagnosis.panel.is_configured);
    assert!(!state.query.query_error_diagnosis.panel.is_diagnosing);
    assert_eq!(probe.borrow().reads, 2);
    assert_eq!(probe.borrow().requests.len(), 1);
    assert_eq!(probe.borrow().cancelled.as_slice(), &["fixture-diagnosis"]);
    state.open_query_tab("Other editor");
    state.start_query_error_diagnosis(result);
    assert_eq!(
        probe.borrow().reads,
        2,
        "stale result cannot even load profile metadata"
    );
    assert_eq!(probe.borrow().requests.len(), 1);
}

#[test]
fn unreadable_profile_snapshot_cannot_dispatch_with_cached_configuration() {
    let (mut state, _, result) = failed_query();
    let probe = std::rc::Rc::new(std::cell::RefCell::new(ProfileProbe {
        configured: true,
        ..Default::default()
    }));
    state.desktop = Box::new(ProfileHost(probe.clone()));
    state.open_query_error_diagnosis(result);
    assert!(state.ai.native_ai_profiles.configured());
    probe.borrow_mut().unreadable = true;
    state.start_query_error_diagnosis(result);
    assert!(!state.ai.native_ai_profiles.configured());
    assert!(!state.query.query_error_diagnosis.panel.is_configured);
    assert_eq!(probe.borrow().reads, 2);
    assert_eq!(probe.borrow().requests.len(), 1);
    assert_eq!(probe.borrow().cancelled.as_slice(), &["fixture-diagnosis"]);
}
