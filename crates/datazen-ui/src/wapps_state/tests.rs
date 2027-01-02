use super::*;
use datazen_ui_api::types::wapp::{WappAiToolSummary, WappPermission, WappSummary};

#[test]
fn registry_delivery_retains_the_typed_summary_and_rejects_stale_generations() {
    let row = WappSummary {
        id: "fixture.example".into(),
        name: "Synthetic extension".into(),
        version: "1.0.0".into(),
        api_version: datazen_ui_api::types::wapp::WAPP_API_VERSION,
        author: None,
        description: None,
        icon: None,
        enabled: true,
        permissions: vec![WappPermission::CommandInvoke, WappPermission::StorageLocal],
        pages: Vec::new(),
        themes: Vec::new(),
        ai_tools: Some(vec![WappAiToolSummary {
            name: "fixture-ai-summary-only".into(),
            description: None,
            read_only: true,
        }]),
    };
    let mut state = AppState::default();
    state.wapp.wapps_pending = Some(7);
    assert!(!state.deliver_wapp_list(WappListDelivery {
        generation: 6,
        result: Ok(vec![row.clone()]),
    }));
    assert!(state.wapp.wapps.is_empty());
    assert_eq!(state.wapp.wapps_pending, Some(7));
    assert!(state.deliver_wapp_list(WappListDelivery {
        generation: 7,
        result: Ok(vec![row.clone()]),
    }));
    assert_eq!(state.wapp.wapps, vec![row.clone()]);
    assert!(state.wapp.wapps_loaded && state.wapp.wapps_snapshot_known);
    assert_eq!(state.wapp.wapps_pending, None);

    state.wapp.wapps_pending = Some(8);
    assert!(state.deliver_wapp_list(WappListDelivery {
        generation: 8,
        result: Err(WappListError::Unreadable),
    }));
    assert_eq!(state.wapp.wapps, vec![row]);
    assert_eq!(state.wapp.wapps_list_problem, Some(WappListError::Unreadable));
}
