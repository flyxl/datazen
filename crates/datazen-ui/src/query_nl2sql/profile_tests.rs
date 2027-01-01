//! Opening the real Query NL-to-SQL control reads only its local model
//! configuration; a fresh process need not visit Settings or Chat first.
use super::*;
use crate::views::ai::use_model_profile_draft::{default_safety_gate, SafetyPresetKey};
use datazen_ui_api::{
    native_ai_profiles::{NativeAiProfileError, NativeAiProfiles},
    native_sql_generation::NativeSqlGenerationRequest,
    AiModelProfile, AiProviderType, AiSettingsConfig,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Probe {
    reads: usize,
    configured: bool,
    unreadable: bool,
}

struct ProfileHost(Rc<RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(ProfileHost, except AiPort);

impl datazen_ui_api::ports::ConnectionPort for ProfileHost {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(vec![])
    }
}
impl datazen_ui_api::ports::TablePort for ProfileHost {}
impl datazen_ui_api::DesktopAdapter for ProfileHost {}

impl datazen_ui_api::ports::AiPort for ProfileHost {
    fn supports_native_ai_profiles(&self) -> bool {
        true
    }

    fn read_native_ai_profiles(&self) -> NativeAiProfiles {
        let mut probe = self.0.borrow_mut();
        probe.reads += 1;
        if probe.unreadable {
            return Err(NativeAiProfileError::Unreadable);
        }
        Ok(AiSettingsConfig {
            active_profile_id: "fixture".into(),
            profiles: if probe.configured {
                vec![AiModelProfile {
                    id: "fixture".into(),
                    name: "Saved local summary".into(),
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

    fn begin_native_sql_generation(&mut self, _: NativeSqlGenerationRequest) -> Option<String> {
        panic!("opening the panel must not generate or run SQL")
    }

    fn begin_native_ai_chat(
        &mut self,
        _: datazen_ui_api::native_ai_chat::NativeAiChatRequest,
    ) -> Option<String> {
        panic!("opening the panel must not send any provider request")
    }

    fn list_native_ai_context_files(&self) -> Option<Vec<datazen_ui_api::ContextEntry>> {
        panic!("opening the panel must not read context files")
    }
}

fn fixture() -> (AppState, Rc<RefCell<Probe>>) {
    let mut state = AppState::default();
    state.active = Section::Workspace;
    state.open_query_tab("NL-to-SQL").expect("real query tab");
    let probe = Rc::new(RefCell::new(Probe {
        configured: true,
        ..Default::default()
    }));
    state.desktop = Box::new(ProfileHost(probe.clone()));
    assert!(state
        .query_editor_viewport()
        .is_some_and(|owner| owner.owns_current_query(&state)));
    (state, probe)
}

#[test]
fn cold_current_query_opens_configured_panel_without_a_provider_call() {
    let (mut state, probe) = fixture();
    assert!(!state.native_ai_profiles.configured());
    assert_eq!(probe.borrow().reads, 0);
    state.toggle_query_nl2sql();
    assert!(state.query_nl2sql.visible);
    assert!(state.query_nl2sql.vm.is_configured);
    assert!(state.native_ai_profiles.configured());
    assert_eq!(probe.borrow().reads, 1);
    state.toggle_query_nl2sql();
    assert!(!state.query_nl2sql.visible);
    assert_eq!(probe.borrow().reads, 1, "closing does not reload metadata");

    // The next explicit open must not advertise a stale cached profile
    // after it was removed or the local repository became unreadable.
    probe.borrow_mut().configured = false;
    state.toggle_query_nl2sql();
    assert!(!state.query_nl2sql.vm.is_configured);
    assert_eq!(probe.borrow().reads, 2);
    state.toggle_query_nl2sql();
    probe.borrow_mut().configured = true;
    state.toggle_query_nl2sql();
    assert!(state.query_nl2sql.vm.is_configured);
    state.toggle_query_nl2sql();
    probe.borrow_mut().unreadable = true;
    state.toggle_query_nl2sql();
    assert!(!state.query_nl2sql.vm.is_configured);
    assert!(!state.native_ai_profiles.configured());
    assert_eq!(probe.borrow().reads, 4);
}

#[test]
fn a_stale_non_query_open_does_not_even_load_profile_metadata() {
    let (mut state, probe) = fixture();
    state.active = Section::Settings;
    state.toggle_query_nl2sql();
    assert!(!state.query_nl2sql.vm.is_configured);
    assert_eq!(probe.borrow().reads, 0);
}
