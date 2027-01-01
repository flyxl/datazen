use crate::live::tests::opened_sqlite_adapter;

#[test]
fn startup_keeps_default_and_strict_fk_prediction_authority_distinct() {
    let cases: &[(Option<&str>, Option<bool>)] = &[
        (None, Some(false)),
        (Some("   \n\t"), None),
        (Some("{"), None),
        (Some("null"), None),
        (Some("{}"), Some(false)),
        (Some(r#"{"enableFkPrediction":"true"}"#), None),
        (
            Some(r#"{"enableFkPrediction":true,"future":{"keep":9007199254740993}}"#),
            Some(true),
        ),
    ];
    for (contents, expected) in cases {
        let fixture = tempfile::tempdir().unwrap();
        let settings = fixture.path().join("settings.json");
        if let Some(text) = contents {
            std::fs::write(&settings, text).unwrap();
        }
        let adapter = opened_sqlite_adapter(fixture.path(), "live.db", true);
        assert_eq!(
            adapter
                .current_fk_prediction()
                .map(|preference| preference.enabled),
            *expected,
        );
        match contents {
            Some(original) => assert_eq!(std::fs::read_to_string(&settings).unwrap(), *original),
            None => assert!(!settings.exists()),
        }
    }
}
