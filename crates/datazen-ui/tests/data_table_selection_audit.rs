use datazen_ui::i18n::{has, t};

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

#[test]
fn all_seven_keys_resolve_to_localized_text_not_key_echoes() {
    for key in [
        "common.selectAll",
        "dataTable.selected",
        "common.rows",
        "dataTable.selectionSummary",
        "dataTable.deleteRow",
        "export.export",
        "common.loading",
    ] {
        assert!(has(key), "{key} is absent from the locale pack");
        let value = t(key);
        assert_ne!(value, key, "{key} echoed back instead of being translated");
        assert!(
            has_cjk(value),
            "{key} resolved to non-localized text: {value:?}"
        );
    }
}
