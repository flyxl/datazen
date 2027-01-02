use super::*;
use datazen::workspace_apps::summary::{
    WappPageSummary as CorePage, WappThemeSummary as CoreTheme,
};

fn old_decoder(summary: CoreSummary) -> Result<WappSummary, ()> {
    let json = serde_json::to_value(summary).map_err(|_| ())?;
    serde_json::from_value(json).map_err(|_| ())
}

fn representative_summary() -> CoreSummary {
    CoreSummary {
        id: "acme.example".into(),
        name: "应用 🧪".into(),
        version: "2.0.0+build".into(),
        api_version: 2,
        author: Some("".into()),
        description: Some("Résumé\n".into()),
        icon: Some("assets/mark.svg".into()),
        enabled: true,
        permissions: [
            "ui:notify",
            "command:invoke",
            "context:connections",
            "storage:local",
            "session:stateful",
            "command:invoke",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
        pages: vec![
            CorePage {
                id: "second".into(),
                title: "页面二".into(),
                icon: None,
            },
            CorePage {
                id: "first".into(),
                title: "".into(),
                icon: Some("".into()),
            },
        ],
        themes: vec![
            CoreTheme {
                id: "moon".into(),
                name: "月亮".into(),
                modes: vec!["dark".into(), "light".into()],
            },
            CoreTheme {
                id: "sun".into(),
                name: "".into(),
                modes: Vec::new(),
            },
        ],
        ai_tools: vec![
            CoreAiTool {
                name: "query".into(),
                description: "".into(),
                read_only: true,
            },
            CoreAiTool {
                name: "execute".into(),
                description: "写入 \u{03b1}".into(),
                read_only: false,
            },
            CoreAiTool {
                name: "spaces".into(),
                description: "  ".into(),
                read_only: false,
            },
        ],
    }
}

fn assert_matches_wire(summary: CoreSummary) -> WappSummary {
    let expected_core_wire = serde_json::to_value(&summary).unwrap();
    let expected = old_decoder(summary.clone()).unwrap();
    let name_ptr = summary.name.as_ptr();
    let page_ptr = summary.pages.as_ptr();
    let theme_ptr = summary.themes.as_ptr();
    let actual = from_core(summary).unwrap();
    assert_eq!(actual.name.as_ptr(), name_ptr);
    assert_eq!(actual.pages.as_ptr(), page_ptr);
    assert_eq!(actual.themes.as_ptr(), theme_ptr);
    assert_eq!(actual, expected);
    assert_eq!(serde_json::to_value(&actual).unwrap(), expected_core_wire);
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
    actual
}

#[test]
fn populated_summary_matches_exact_previous_wire_and_keeps_order() {
    let actual = assert_matches_wire(representative_summary());
    assert_eq!(actual.author.as_deref(), Some(""));
    assert_eq!(actual.permissions[0], WappPermission::UiNotify);
    assert_eq!(actual.permissions[5], WappPermission::CommandInvoke);
    assert_eq!(actual.pages[0].id, "second");
    assert_eq!(actual.themes[0].modes, ["dark", "light"]);
    let tools = actual.ai_tools.unwrap();
    assert_eq!(tools[0].description, None);
    assert_eq!(tools[1].description.as_deref(), Some("写入 α"));
    assert_eq!(tools[2].description.as_deref(), Some("  "));
    assert!(tools[0].read_only);
    assert!(!tools[1].read_only);
}

#[test]
fn omitted_summary_fields_and_empty_collections_match_previous_wire() {
    let mut summary = representative_summary();
    summary.author = None;
    summary.description = None;
    summary.icon = None;
    summary.enabled = false;
    summary.permissions.clear();
    summary.pages.clear();
    summary.themes.clear();
    summary.ai_tools.clear();
    let actual = assert_matches_wire(summary);
    let wire = serde_json::to_value(&actual).unwrap();
    for omitted in ["author", "description", "icon", "aiTools"] {
        assert!(wire.get(omitted).is_none());
    }
    for empty in ["permissions", "pages", "themes"] {
        assert_eq!(wire[empty], serde_json::json!([]));
    }
    assert!(!actual.enabled);
}

#[test]
fn unexpected_permissions_still_reject_the_complete_summary() {
    for unknown in ["", "unknown", "ui:Notify", "storage:local ", "权限"] {
        let mut summary = representative_summary();
        summary.permissions.push(unknown.into());
        assert_eq!(old_decoder(summary.clone()), Err(()));
        assert_eq!(from_core(summary), Err(()));
    }
}

#[test]
fn read_list_preserves_the_authorized_registry_projection() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let root_path = fs::canonicalize(root.path()).unwrap();
    let mut before = Vec::new();
    for (id, enabled, name) in [
        ("acme.second", false, "Theme"),
        ("acme.first", true, "Theme"),
        ("acme.third", true, "另一个主题"),
    ] {
        let package = root_path.join("wapps").join(id);
        fs::create_dir_all(&package).unwrap();
        let manifest_path = package.join("manifest.json");
        let manifest = serde_json::to_vec(&serde_json::json!({
            "id": id,
            "name": name,
            "version": "1.0.0",
            "apiVersion": 2,
            "author": "Acme",
            "entry": "index.html",
            "contributes": {
                "pages": [{"id": "main", "title": "主页"}],
                "themes": [{"id": "theme", "name": "测试", "tokensCss": "tokens.css", "modes": ["light", "dark"]}]
            },
            "permissions": ["command:invoke", "storage:local"],
            "ai": {
                "tools": [{
                    "name": "describe",
                    "readOnly": true,
                    "command": "query",
                    "connection": "synthetic-connection-id",
                    "database": "synthetic-db",
                    "inputSchema": {"type":"object"},
                    "input": {"sql": "synthetic-sql-sentinel"}
                }]
            }
        })).unwrap();
        fs::write(&manifest_path, &manifest).unwrap();
        before.push((manifest_path, manifest));
        let css = package.join("tokens.css");
        let css_content = b":root { --c-accent: blue; }".to_vec();
        fs::write(&css, &css_content).unwrap();
        before.push((css, css_content));
        let html = package.join("index.html");
        fs::write(&html, b"<html>fixture</html>").unwrap();
        before.push((html, b"<html>fixture</html>".to_vec()));
        if enabled {
            let marker = package.join(".enabled");
            fs::write(&marker, b"1\n").unwrap();
            before.push((marker, b"1\n".to_vec()));
        }
    }
    let expected = super::super::read_ai_manifests(&root_path)
        .unwrap()
        .iter()
        .map(CoreSummary::from)
        .map(|summary| old_decoder(summary).unwrap())
        .collect::<Vec<_>>();
    let found = super::super::read_list(&root_path).unwrap();
    assert_eq!(found, expected);
    assert_eq!(
        found
            .iter()
            .map(|wapp| (wapp.id.as_str(), wapp.enabled))
            .collect::<Vec<_>>(),
        [
            ("acme.first", true),
            ("acme.second", false),
            ("acme.third", true)
        ]
    );
    let wire = serde_json::to_string(&found).unwrap();
    for never_projected in [
        "synthetic-connection-id",
        "synthetic-db",
        "synthetic-sql-sentinel",
        "inputSchema",
    ] {
        assert!(!wire.contains(never_projected));
    }
    for (path, content) in before {
        assert_eq!(fs::read(path).unwrap(), content);
    }
    assert!(!root_path.join("wapps/acme.second/.enabled").exists());
}
