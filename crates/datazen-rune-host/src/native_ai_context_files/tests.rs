use super::*;
#[cfg(unix)]
use std::os::unix::fs::symlink;

fn settings(context_dir: Option<&Path>) -> serde_json::Value {
    context_dir.map_or_else(
        || serde_json::json!({}),
        |path| serde_json::json!({ "contextDir": path }),
    )
}

#[test]
fn lists_only_visible_allowlisted_files_and_reads_selected_content() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path().join("contexts");
    std::fs::create_dir_all(root.join("schemas")).unwrap();
    std::fs::write(root.join("schemas/users.sql"), "select 1").unwrap();
    std::fs::write(root.join("notes.md"), "schema notes").unwrap();
    std::fs::write(root.join("secret.env"), "ignored").unwrap();
    std::fs::write(root.join(".hidden.sql"), "ignored").unwrap();
    std::fs::create_dir(root.join(".private")).unwrap();
    std::fs::write(root.join(".private/ignored.sql"), "ignored").unwrap();

    let entries = list(data.path(), &settings(None));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name, "notes.md");
    assert_eq!(entries[1].name, "schemas");
    let read = read_selected(data.path(), &settings(None), &["schemas".into()]).unwrap();
    assert_eq!(read, vec![("schemas/users.sql".into(), "select 1".into())]);
}

#[cfg(unix)]
#[test]
fn rejects_paths_outside_context_root_and_oversized_files() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path().join("contexts");
    let outside = data.path().join("outside.sql");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&outside, "outside").unwrap();
    symlink(&outside, root.join("escape.sql")).unwrap();
    std::fs::write(
        root.join("large.sql"),
        vec![b'x'; MAX_FILE_SIZE as usize + 1],
    )
    .unwrap();
    let config = settings(None);

    assert!(read_selected(data.path(), &config, &["../outside.sql".into()]).is_err());
    assert!(read_selected(data.path(), &config, &["escape.sql".into()]).is_err());
    assert!(read_selected(data.path(), &config, &["large.sql".into()]).is_err());
}

#[test]
fn honors_the_explicit_context_directory_setting() {
    let data = tempfile::tempdir().unwrap();
    let custom = data.path().join("custom-context");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(custom.join("schema.yaml"), "tables: []").unwrap();
    assert_eq!(list(data.path(), &settings(Some(&custom))).len(), 1);
}
