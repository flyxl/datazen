use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

/// The handshake literal: the frontend constant must equal the kernel's
/// own `WAPP_API_VERSION` (the whole point of the twin).
#[test]
fn the_api_version_handshake_is_two() {
    assert_eq!(WAPP_API_VERSION, 2);
}

/// The five permission strings — the kernel enum's serde renames, the
/// only spellings a TS union accepts.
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

/// The manifest wire: camelCase legs, optional legs absent, the AI
/// block's command union, and a decode that keeps unknown fields out of
/// the TS view (a present `backend` leg rides — the kernel's rule, not
/// the mirror's, rejects it).
#[test]
fn a_manifest_round_trips_the_kernel_wire_shape() {
    let manifest = WappManifest {
        id: "acme.quick-notes".into(),
        name: "Quick Notes".into(),
        version: "1.2.0".into(),
        api_version: WAPP_API_VERSION,
        author: None,
        description: Some("Notes in a workspace page".into()),
        icon: Some("assets/icon.png".into()),
        entry: Some("dist/index.html".into()),
        contributes: WappContributions {
            pages: vec![WappPageContribution {
                id: "notes".into(),
                title: "Notes".into(),
                icon: None,
                show_in: "workspace".into(),
            }],
            themes: vec![WappThemeContribution {
                id: "slate".into(),
                name: "Slate".into(),
                tokens_css: "themes/slate/tokens.css".into(),
                modes: vec!["light".into(), "dark".into()],
                preview_image: None,
                editor_json: Some("themes/slate/editor.json".into()),
                charts_json: None,
                icons_dir: None,
            }],
        },
        permissions: vec![WappPermission::ContextConnections],
        backend: None,
        ai: Some(WappAiContribution {
            tools: vec![WappAiTool {
                name: "search_notes".into(),
                description: Some("Search the notes".into()),
                read_only: true,
                command: WappAiToolCommand::Query,
                connection: "primary".into(),
                database: None,
                input_schema: BTreeMap::from([("type".into(), serde_json::json!("object"))]),
                input: None,
            }],
        }),
    };
    let wire = encode(&manifest);
    // camelCase law spot pins.
    assert_eq!(wire["apiVersion"], serde_json::json!(2));
    assert_eq!(wire["contributes"]["pages"][0]["showIn"], "workspace");
    assert_eq!(wire["ai"]["tools"][0]["inputSchema"]["type"], "object");
    assert!(
        wire.get("author").is_none(),
        "an absent optional stays absent"
    );
    let back: WappManifest = decode(wire);
    assert_eq!(back, manifest);
}

/// The `WappSummary` payload: the enabled row with its three summary
/// lists (pages, themes, ai tools).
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

/// A summary without AI tools omits the leg (the `Present only when…`
/// law — not an explicit null).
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
