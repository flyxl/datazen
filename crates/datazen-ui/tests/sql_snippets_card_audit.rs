//! Mounted SQL snippets in Settings.

#[path = "common/mounted_settings.rs"]
mod mounted_settings;

use datazen_ui::components::sql_editor::snippets::builtin::builtin_sql_snippets;

use datazen_ui_api::{native_legacy_snippets::Request, Snippet, SnippetMetadata};
use mounted_settings::{has, mount, press, replace, text_of};

fn custom() -> Vec<Snippet> {
    ["myq*", "cnt*"]
        .into_iter()
        .enumerate()
        .map(|(i, prefix)| Snippet {
            name: prefix.to_owned(),
            sql: format!("SELECT {prefix}\nFROM t;"),
            metadata: Some(SnippetMetadata {
                id: format!("user-s{}", i + 1),
                description: format!("{prefix} description"),
            }),
        })
        .collect()
}

#[test]
fn the_empty_face_mounts() {
    let (rt, probe) = mount("editor", vec![]);
    for key in [
        "settings-snippets",
        "settings-snippets-header",
        "settings-snippets-heading",
        "snippet-add",
        "settings-snippets-custom",
        "settings-snippets-custom-heading",
        "settings-snippets-empty",
    ] {
        assert!(has(&rt, key), "{key} renders");
    }
    assert!(text_of(&rt, "settings-snippets-custom-heading").contains("(0)"));
    assert!(!has(&rt, "settings-snippets-custom-list"));
    assert!(!has(&rt, "snippet-edit-dialog"));
    assert!(!has(&rt, "confirm-dialog"));
    assert!(probe.borrow().writes.is_empty());
}

#[test]
fn the_custom_rows_render() {
    let (rt, _) = mount("editor", custom());
    assert!(has(&rt, "settings-snippets-custom-list"));
    assert!(!has(&rt, "settings-snippets-empty"));
    assert!(text_of(&rt, "settings-snippets-custom-heading").contains("(2)"));
    for (index, prefix) in ["myq*", "cnt*"].into_iter().enumerate() {
        assert!(has(&rt, &format!("snippet-row-{index}")));
        assert!(has(&rt, &format!("snippet-edit-{index}")));
        assert!(has(&rt, &format!("snippet-delete-{index}")));
        assert_eq!(
            text_of(&rt, &format!("snippet-description-{index}")),
            format!("{prefix} description")
        );
        assert_eq!(
            text_of(&rt, &format!("snippet-summary-{index}")),
            format!("SELECT {prefix} FROM t;")
        );
    }
}

#[test]
fn the_add_flow_persists_through_the_dialog() {
    let (mut rt, probe) = mount("editor", vec![]);
    press(&mut rt, "snippet-add");
    assert!(has(&rt, "snippet-edit-dialog"));
    press(&mut rt, "snippet-save");
    assert!(has(&rt, "snippet-edit-dialog"));
    assert!(has(&rt, "snippet-add-error"));
    assert!(probe.borrow().writes.is_empty());
    replace(&mut rt, "snippet-name-input", "mynew*");
    replace(&mut rt, "snippet-sql-input", "SELECT 9;");
    press(&mut rt, "snippet-save");
    assert!(!has(&rt, "snippet-edit-dialog"));
    assert_eq!(
        probe.borrow().writes,
        [Request::AddSettings {
            prefix: "mynew*".into(),
            sql: "SELECT 9;".into(),
            description: String::new(),
        }]
    );
    assert_eq!(probe.borrow().snippets.len(), 1);
    assert_eq!(probe.borrow().snippets[0].name, "mynew*");
    assert!(has(&rt, "snippet-row-0"));
    assert_eq!(text_of(&rt, "snippet-summary-0"), "SELECT 9;");
}

#[test]
fn the_edit_flow_replaces_by_id() {
    let (mut rt, probe) = mount("editor", custom());
    press(&mut rt, "snippet-edit-0");
    assert!(has(&rt, "snippet-edit-dialog"));
    replace(&mut rt, "snippet-name-input", "edited*");
    press(&mut rt, "snippet-save");
    assert_eq!(
        probe.borrow().writes,
        [Request::EditSettings {
            expected: custom()[0].clone(),
            prefix: "edited*".into(),
            sql: "SELECT myq*\nFROM t;".into(),
            description: "myq* description".into(),
        }]
    );
    let p = probe.borrow();
    assert_eq!(p.snippets.len(), 2, "both rows survive");
    assert_eq!(p.snippets[0].metadata, custom()[0].metadata);
    assert_eq!(p.snippets[0].name, "edited*");
    assert_eq!(p.snippets[1], custom()[1]);
    assert!(!has(&rt, "snippet-edit-dialog"));
}

#[test]
fn the_delete_confirm_flow() {
    let (mut rt, probe) = mount("editor", custom());
    press(&mut rt, "snippet-delete-0");
    assert!(has(&rt, "confirm-dialog"));
    assert!(probe.borrow().writes.is_empty());
    press(&mut rt, "confirm-dialog-cancel");
    assert!(!has(&rt, "confirm-dialog"));
    assert!(probe.borrow().writes.is_empty());
    assert_eq!(probe.borrow().snippets, custom());
    assert!(has(&rt, "snippet-row-0"));

    press(&mut rt, "snippet-delete-0");
    assert!(has(&rt, "confirm-dialog"));
    press(&mut rt, "confirm-dialog-ok");
    assert!(!has(&rt, "confirm-dialog"));
    assert_eq!(
        probe.borrow().writes,
        [Request::Delete {
            expected: custom()[0].clone()
        }]
    );
    assert_eq!(probe.borrow().snippets, custom()[1..]);
    assert_eq!(text_of(&rt, "snippet-summary-0"), "SELECT cnt* FROM t;");
    assert!(!has(&rt, "snippet-row-1"));
}
