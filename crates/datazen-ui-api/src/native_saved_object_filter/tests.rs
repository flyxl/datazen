use super::*;

#[test]
fn bounded_prefs_cap_utf8_bytes_before_normalizing_draft() {
    let include = |pattern| ObjectFilterPrefs {
        table_name_include: Some(pattern),
        ..Default::default()
    };
    assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2))).is_some());
    assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2 + 1))).is_none());
    assert!(BoundedPrefs::new(include(" ".repeat(MAX_PATTERN_BYTES + 1))).is_none());
    let normalized = BoundedPrefs::new(include("  app_*  ".into())).unwrap();
    assert_eq!(
        normalized.prefs().table_name_include.as_deref(),
        Some("app_*")
    );
}

#[test]
fn system_table_metadata_applies_to_the_exact_database_and_schema() {
    let attachment = Attachment {
        session: Session {
            connection_id: "profile".into(),
            generation: 1,
        },
        prefs: BoundedPrefs::new(ObjectFilterPrefs {
            hide_system_schemas: Some(true),
            table_name_include: Some("shared".into()),
            ..ObjectFilterPrefs::default()
        })
        .unwrap(),
        system_tables: Arc::new(BTreeMap::from([(
            "app".into(),
            BTreeMap::from([("catalog".into(), BTreeSet::from(["shared".into()]))]),
        )])),
    };
    assert!(!attachment.shows_relation("app", "catalog", "shared"));
    assert!(attachment.shows_relation("app", "public", "shared"));
    assert!(attachment.shows_relation("second", "catalog", "shared"));
    assert!(!attachment.shows_relation("app", "information_schema", "shared"));
    assert!(!attachment.shows_relation("postgres", "public", "shared"));
    assert!(!attachment.shows_relation("app", "public", "other"));
}
