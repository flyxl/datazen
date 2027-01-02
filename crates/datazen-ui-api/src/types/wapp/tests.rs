use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn the_api_version_handshake_is_two() {
    assert_eq!(WAPP_API_VERSION, 2);
}

#[test]
fn the_permission_literals_match_the_kernel_renames() {
    let pairs = [
        (WappPermission::ContextConnections, "context:connections"),
        (WappPermission::CommandInvoke, "command:invoke"),
        (WappPermission::SessionStateful, "session:stateful"),
        (WappPermission::StorageLocal, "storage:local"),
        (WappPermission::UiNotify, "ui:notify"),
    ];
    for (value, literal) in pairs {
        assert_eq!(value.as_str(), literal);
        let parsed: WappPermission = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}

#[test]
fn a_summary_round_trips_with_the_enabled_flag() {
    let summary = WappSummary {
        id: "acme.quick-notes".into(),
        name: "Quick Notes".into(),
        version: "1.2.0".into(),
        api_version: WAPP_API_VERSION,
        author: Some("ACME".into()),
        description: None,
        icon: None,
        enabled: true,
        permissions: vec![WappPermission::StorageLocal, WappPermission::UiNotify],
        pages: vec![WappPageSummary {
            id: "notes".into(),
            title: "Notes".into(),
            icon: None,
        }],
        themes: vec![WappThemeSummary {
            id: "slate".into(),
            name: "Slate".into(),
            modes: vec!["dark".into()],
        }],
        ai_tools: Some(vec![WappAiToolSummary {
            name: "search_notes".into(),
            description: None,
            read_only: true,
        }]),
    };
    let wire = encode(&summary);
    assert_eq!(wire["enabled"], serde_json::json!(true));
    assert_eq!(wire["permissions"][1], "ui:notify");
    assert_eq!(wire["themes"][0]["modes"][0], "dark");
    let back: WappSummary = decode(wire);
    assert_eq!(back, summary);
}

#[test]
fn a_summary_without_ai_tools_omits_the_leg() {
    let summary = WappSummary {
        id: "x.y".into(),
        name: "X".into(),
        version: "0.1.0".into(),
        api_version: WAPP_API_VERSION,
        author: None,
        description: None,
        icon: None,
        enabled: false,
        permissions: Vec::new(),
        pages: Vec::new(),
        themes: Vec::new(),
        ai_tools: None,
    };
    let wire = encode(&summary);
    assert!(wire.get("aiTools").is_none());
    let back: WappSummary = decode(wire);
    assert_eq!(back, summary);
}
