use super::*;

fn entry(id: &str, subject: &str, status: AiMemoryStatus) -> AiMemoryEntry {
    AiMemoryEntry {
        id: id.to_owned(),
        scope_type: AiMemoryScopeKind::User,
        scope_id: "datazen-native".into(),
        connection_id: None,
        database_name: None,
        schema_name: None,
        table_name: None,
        column_name: None,
        kind: AiMemoryKind::Preference,
        subject: subject.into(),
        content: format!("content for {subject}"),
        structured_json: None,
        source: AiMemorySource::Explicit,
        source_ref: None,
        confidence: 0.8,
        sensitivity: AiMemorySensitivity::Normal,
        status,
        pinned: false,
        conflict: None,
        use_count: 0,
        last_used_at: None,
        expires_at: None,
        created_at: Utc::now().to_rfc3339(),
        updated_at: Utc::now().to_rfc3339(),
    }
}

#[test]
fn encrypted_store_lists_filters_stats_and_exports_without_plaintext() {
    let temp = tempfile::tempdir().unwrap();
    let store = NativeAiMemoryStore::with_file_key(temp.path());
    store
        .transact(|entries| {
            entries.push(entry(
                "memory-a",
                "Synthetic preference",
                AiMemoryStatus::Candidate,
            ));
            entries.push(entry(
                "memory-b",
                "Other preference",
                AiMemoryStatus::Active,
            ));
            Ok(((), true))
        })
        .unwrap();
    let bytes = fs::read(store.path()).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Synthetic preference"));

    let page = store
        .list(&AiMemoryListParams {
            query: Some("synthetic".into()),
            status: Some(AiMemoryStatus::Candidate),
            ..AiMemoryListParams::default()
        })
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.entries[0].id, "memory-a");
    let stats = store.stats().unwrap();
    assert_eq!(stats.total, 2);
    assert_eq!(stats.by_status.get("candidate"), Some(&1));
    assert!(store
        .export("markdown", None)
        .unwrap()
        .contains("Synthetic preference"));
}

#[test]
fn confirm_archives_same_slot_and_reject_delete_are_persistent() {
    let temp = tempfile::tempdir().unwrap();
    let store = NativeAiMemoryStore::with_file_key(temp.path());
    store
        .transact(|entries| {
            entries.push(entry("memory-old", "Use UTC", AiMemoryStatus::Active));
            entries.push(entry(
                "memory-new",
                " use   utc ",
                AiMemoryStatus::Candidate,
            ));
            Ok(((), true))
        })
        .unwrap();

    assert_eq!(
        store.confirm("memory-new").unwrap().status,
        AiMemoryStatus::Active
    );
    let old = store
        .list(&AiMemoryListParams {
            status: Some(AiMemoryStatus::Archived),
            ..AiMemoryListParams::default()
        })
        .unwrap();
    assert_eq!(old.entries[0].id, "memory-old");
    assert_eq!(
        store.reject("memory-new").unwrap().status,
        AiMemoryStatus::Rejected
    );
    assert!(store.delete("memory-old").unwrap());
    assert_eq!(
        NativeAiMemoryStore::with_file_key(temp.path())
            .stats()
            .unwrap()
            .total,
        1
    );
}

#[test]
fn private_store_rejects_organization_and_secret_entries() {
    let mut org = entry("org", "Org memory", AiMemoryStatus::Active);
    org.scope_type = AiMemoryScopeKind::Org;
    assert!(validate_entries(&[org]).is_err());
    let mut secret = entry("secret", "Sensitive", AiMemoryStatus::Active);
    secret.sensitivity = AiMemorySensitivity::Secret;
    assert!(validate_entries(&[secret]).is_err());
}

#[test]
fn explicit_memory_create_is_encrypted_private_and_queryable() {
    let temp = tempfile::tempdir().unwrap();
    let store = NativeAiMemoryStore::with_file_key(temp.path());
    let saved = store
        .create(AiMemoryCreateInput {
            id: Some("remembered".to_owned()),
            scope_type: AiMemoryScopeKind::User,
            scope_id: None,
            connection_id: None,
            database_name: None,
            schema_name: None,
            table_name: None,
            column_name: None,
            kind: AiMemoryKind::Preference,
            subject: " Use UTC ".to_owned(),
            content: "Format reports in UTC".to_owned(),
            structured_json: None,
            source: Some(AiMemorySource::Explicit),
            source_ref: Some("isolated-session".to_owned()),
            confidence: Some(0.6),
            sensitivity: Some(AiMemorySensitivity::Normal),
            status: Some(AiMemoryStatus::Candidate),
            pinned: Some(false),
            expires_at: None,
        })
        .unwrap();
    assert_eq!(saved.scope_id, "datazen-native");
    assert_eq!(saved.subject, "Use UTC");
    assert_eq!(saved.status, AiMemoryStatus::Candidate);
    assert_eq!(saved.confidence, 0.6);
    let encrypted = fs::read(store.path()).unwrap();
    assert!(!String::from_utf8_lossy(&encrypted).contains("Format reports in UTC"));
    let page = store
        .list(&AiMemoryListParams {
            query: Some("UTC".to_owned()),
            ..AiMemoryListParams::default()
        })
        .unwrap();
    assert_eq!(page.entries, [saved]);

    let mut org = AiMemoryCreateInput {
        id: None,
        scope_type: AiMemoryScopeKind::Org,
        scope_id: Some("org".to_owned()),
        connection_id: None,
        database_name: None,
        schema_name: None,
        table_name: None,
        column_name: None,
        kind: AiMemoryKind::Preference,
        subject: "Org preference".to_owned(),
        content: "Do not store organization memories locally".to_owned(),
        structured_json: None,
        source: Some(AiMemorySource::Explicit),
        source_ref: None,
        confidence: None,
        sensitivity: None,
        status: None,
        pinned: None,
        expires_at: None,
    };
    assert!(store.create(org.clone()).is_err());
    org.scope_type = AiMemoryScopeKind::Connection;
    org.scope_id = Some("connection-a".to_owned());
    assert!(store.create(org).is_err());
}

#[test]
fn user_selected_exports_are_written_atomically_and_reject_relative_paths() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("memories.json");
    let store = NativeAiMemoryStore::with_file_key(temp.path());
    store.save_export(&path, "[\"synthetic\"]").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "[\"synthetic\"]");
    assert!(store.save_export(Path::new("memories.json"), "[]").is_err());
    fs::create_dir_all(&store.dir).unwrap();
    assert!(store.save_export(&store.path(), "[]").is_err());
}
