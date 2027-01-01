use super::*;

fn temp_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "datazen-rune-snippets-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("snippets.json")
}

#[test]
fn snippets_round_trip_through_the_file() {
    let path = temp_path("round-trip");
    let store = FileSnippets::open(&path).unwrap();
    store
        .save(
            "top customers",
            "SELECT * FROM customers ORDER BY spend DESC",
        )
        .unwrap();
    assert!(
        store.save("top customers", "SELECT 1").is_err(),
        "a duplicate name is refused"
    );
    store
        .save(
            "by city",
            "SELECT city, count(*) FROM customers GROUP BY city",
        )
        .unwrap();
    store
        .update(
            "by city",
            "SELECT city, count(*) AS n FROM customers GROUP BY city",
        )
        .unwrap();
    assert!(
        store.update("no such", "SELECT 1").is_err(),
        "an unknown name is refused"
    );

    // Through a fresh store over the same file: persistence.
    let store = FileSnippets::open(&path).unwrap();
    let snippets = store.list();
    assert_eq!(snippets.len(), 2);
    assert_eq!(snippets[0].name, "top customers");
    assert_eq!(
        snippets[1].sql, "SELECT city, count(*) AS n FROM customers GROUP BY city",
        "the update survived the reopen"
    );

    store.delete("top customers").unwrap();
    assert!(
        store.delete("top customers").is_err(),
        "a second delete is refused"
    );
    let store = FileSnippets::open(&path).unwrap();
    assert_eq!(store.list().len(), 1, "the delete survived the reopen");
}

#[test]
#[cfg(not(unix))]
fn failed_create_update_and_delete_leave_the_live_and_disk_snapshots_unchanged() {
    let path = temp_path("failed-writes");
    let sentinel = b"[ { \"name\": \"Existing snippet\", \"sql\": \"SELECT 1;\" } ]\n";
    std::fs::write(&path, sentinel).unwrap();
    let store = FileSnippets::open(&path).unwrap();
    let original = store.list();
    assert_eq!(original.len(), 1);

    // A directory at the temporary file path blocks the actual write
    // portably, including under an account that ignores file modes.
    let obstruction = path.with_extension("json.tmp");
    std::fs::create_dir(&obstruction).unwrap();
    let assert_unchanged = || {
        assert_eq!(store.list(), original, "no phantom in-memory change");
        assert_eq!(
            std::fs::read(&path).unwrap().as_slice(),
            &sentinel[..],
            "original bytes preserved"
        );
        assert_eq!(FileSnippets::open(&path).unwrap().list(), original);
    };
    assert!(store.save("New snippet", "SELECT 3;").is_err());
    assert_unchanged();
    assert!(store.update("Existing snippet", "SELECT 2;").is_err());
    assert_unchanged();
    assert!(store.delete("Existing snippet").is_err());
    assert_unchanged();

    std::fs::remove_dir(&obstruction).unwrap();
    store.save("New snippet", "SELECT 3;").unwrap();
    store.update("Existing snippet", "SELECT 2;").unwrap();
    let updated = store.list();
    assert_eq!(updated[0].sql, "SELECT 2;");
    assert_eq!(
        updated[1].name, "New snippet",
        "insertion order survives retry"
    );
    assert_eq!(FileSnippets::open(&path).unwrap().list(), updated);
    store.delete("Existing snippet").unwrap();
    assert_eq!(store.list().as_slice(), &updated[1..]);
    assert_eq!(
        FileSnippets::open(&path).unwrap().list().as_slice(),
        &updated[1..]
    );
}

#[test]
fn an_empty_or_missing_file_starts_empty() {
    let path = temp_path("empty");
    let store = FileSnippets::open(&path).unwrap();
    assert!(store.list().is_empty(), "a missing file is an empty store");
    std::fs::write(&path, "   ").unwrap();
    let store = FileSnippets::open(&path).unwrap();
    assert!(store.list().is_empty(), "a blank file is an empty store");
}

#[test]
fn immutable_snippet_snapshot_reuses_the_current_owner_until_a_real_publish() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.json");
    let store = FileSnippets::open(&path).unwrap();
    let empty = store.snapshot();
    assert!(Arc::ptr_eq(&empty, &store.snapshot()));
    store.save("keep", "SELECT '中文';").unwrap();
    let first = store.snapshot();
    assert!(!Arc::ptr_eq(&empty, &first));
    assert!(empty.is_empty());
    assert!(Arc::ptr_eq(&first, &store.snapshot()));
    assert_eq!(first.as_ref(), &store.list());
    let raw = std::fs::read(&path).unwrap();
    assert!(store.save("keep", "SELECT 2").is_err());
    assert!(store.update("missing", "SELECT 3").is_err());
    assert!(store.delete("missing").is_err());
    assert!(Arc::ptr_eq(&first, &store.snapshot()));
    assert_eq!(std::fs::read(&path).unwrap(), raw);

    store.update("keep", "SELECT 4").unwrap();
    let updated = store.snapshot();
    assert!(!Arc::ptr_eq(&first, &updated));
    assert_eq!(first[0].sql, "SELECT '中文';");
    assert_eq!(updated[0].sql, "SELECT 4");
    assert!(Arc::ptr_eq(&updated, &store.snapshot()));
    assert_eq!(&FileSnippets::open(&path).unwrap().list(), updated.as_ref());

    store.delete("keep").unwrap();
    let removed = store.snapshot();
    assert!(!Arc::ptr_eq(&updated, &removed));
    assert!(removed.is_empty());
    assert_eq!(updated[0].sql, "SELECT 4");
    assert!(FileSnippets::open(&path).unwrap().list().is_empty());
}

#[cfg(unix)]
#[test]
fn stale_external_snippet_edit_does_not_publish_but_exact_refresh_does() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snippets.json");
    let original = br#"[{"name":"keep","sql":"SELECT 1"}]"#;
    std::fs::write(&path, original).unwrap();
    let store = FileSnippets::open(&path).unwrap();
    let held = store.snapshot();
    let replacement = br#"[ {"name":"keep","sql":"SELECT 2","future":42} ]"#;
    std::fs::write(&path, replacement).unwrap();
    assert!(store.update("keep", "SELECT 3").is_err());
    assert!(store.delete("keep").is_err());
    assert!(Arc::ptr_eq(&held, &store.snapshot()));
    assert_eq!(std::fs::read(&path).unwrap(), replacement);

    let refreshed = store.refresh_latest().unwrap();
    let next = store.snapshot();
    assert!(!Arc::ptr_eq(&held, &next));
    assert_eq!(next.as_ref(), &refreshed);
    assert_eq!(held[0].sql, "SELECT 1");
    assert_eq!(next[0].sql, "SELECT 2");
    assert_eq!(std::fs::read(&path).unwrap(), replacement);
}
