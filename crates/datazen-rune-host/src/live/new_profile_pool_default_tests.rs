use super::{
    connection_draft_record, new_profile_pool_default, seed_new_profile_pool_default,
    stored_pool_default, update_pool_default,
};
use datazen_ui_api::ConnectionDraft;
use serde_json::json;

#[test]
fn canonical_pool_drivers_only_and_complete_integer_range() {
    for engine in ["postgresql", "mysql"] {
        for n in [1, 7, 10, 100] {
            assert_eq!(
                new_profile_pool_default(engine, &json!({"connectionPoolSize": n})),
                Some(n)
            );
        }
    }
    for other in ["sqlite", "redis", "mariadb", "cloudberry", "unknown"] {
        assert_eq!(
            new_profile_pool_default(other, &json!({"connectionPoolSize": 7})),
            None
        );
    }
    for value in [
        json!(0),
        json!(101),
        json!(1.5),
        json!(-1),
        json!("7"),
        json!(true),
        json!(null),
    ] {
        assert_eq!(
            new_profile_pool_default("postgresql", &json!({"connectionPoolSize": value})),
            None
        );
    }
}

#[test]
fn malformed_execution_never_becomes_an_editable_flat_default() {
    for raw in [
        json!({"execution": false}),
        json!({"execution": null, "connectionPoolSize": 7}),
    ] {
        assert_eq!(
            stored_pool_default(&raw),
            Err("Invalid execution settings.")
        );
        assert_eq!(new_profile_pool_default("mysql", &raw), None);
        let mut doc = raw.as_object().unwrap().clone();
        assert_eq!(
            update_pool_default(&mut doc, 10, 8),
            Err("Invalid execution settings.")
        );
        assert_eq!(&doc, raw.as_object().unwrap());
    }
}

#[test]
fn latest_document_blocks_stale_saves_and_preserves_unowned_values() {
    let mut doc = json!({"execution": {"connectionPoolSize": 8, "unrelated": true},
                        "connectionPoolSize": 19, "other": "keep"})
    .as_object()
    .unwrap()
    .clone();
    let before = doc.clone();
    assert!(update_pool_default(&mut doc, 10, 12).is_err());
    assert_eq!(doc, before);
    assert!(update_pool_default(&mut doc, 8, 101).is_err());
    assert_eq!(doc, before);
    update_pool_default(&mut doc, 8, 12).unwrap();
    assert_eq!(
        stored_pool_default(&serde_json::Value::Object(doc.clone())).unwrap(),
        Some(12)
    );
    assert_eq!(doc["connectionPoolSize"], json!(19));
    assert_eq!(doc["execution"]["unrelated"], json!(true));
    assert_eq!(doc["other"], json!("keep"));
}

#[test]
fn a_new_profile_samples_the_file_again_and_never_connects() {
    let root = tempfile::tempdir().unwrap();
    let path = crate::settings::settings_path(root.path());
    let draft = ConnectionDraft {
        engine: "postgresql".into(),
        address: "unreachable.invalid:5432".into(),
        ..ConnectionDraft::default()
    };
    let make = || connection_draft_record(&draft, "new-config".into(), 30, false).unwrap();
    let mut first = make();
    seed_new_profile_pool_default(&mut first, root.path());
    assert_eq!(first.max_pool_size, 10);
    let changed = br#" { "execution": { "connectionPoolSize": 23, "preserve": true } } "#;
    std::fs::write(&path, changed).unwrap();
    let mut second = make();
    seed_new_profile_pool_default(&mut second, root.path());
    assert_eq!(second.max_pool_size, 23);
    assert_eq!(first.max_pool_size, 10);
    assert_eq!(std::fs::read(&path).unwrap().as_slice(), changed);
    let malformed = br#" { "execution": "broken", "connectionPoolSize": 30 } "#;
    std::fs::write(&path, malformed).unwrap();
    let mut third = make();
    seed_new_profile_pool_default(&mut third, root.path());
    assert_eq!(third.max_pool_size, 10);
    assert_eq!(std::fs::read(path).unwrap().as_slice(), malformed);
}

#[test]
fn canonical_document_precedence_and_unchanged_base_configs() {
    assert_eq!(new_profile_pool_default("mysql", &json!({})), None);
    assert_eq!(
        new_profile_pool_default(
            "mysql",
            &json!({
            "execution": {"connectionPoolSize": 8}, "connectionPoolSize": 19
                })
        ),
        Some(8)
    );
    assert_eq!(
        new_profile_pool_default(
            "mysql",
            &json!({
            "execution": {"connectionPoolSize": 0}, "connectionPoolSize": 19
                })
        ),
        None
    );
    // Probes and any caller of the general constructor still use 10;
    // only the ordinary New Connection save applies the preference.
    let draft = ConnectionDraft {
        engine: "mysql".into(),
        address: "fixture.invalid:3306".into(),
        ..ConnectionDraft::default()
    };
    let config = connection_draft_record(&draft, "not-opened".into(), 30, false).unwrap();
    assert_eq!(config.max_pool_size, 10);
}
