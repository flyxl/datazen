use super::*;

#[test]
fn the_two_bases_are_the_official_manual_urls() {
    assert_eq!(
        DOCS_BASE_EN,
        "https://flyxl.github.io/datazen-site/manual.html"
    );
    assert_eq!(
        DOCS_BASE_ZH,
        "https://flyxl.github.io/datazen-site/zh/manual.html"
    );
}

#[test]
fn chinese_detection_is_a_case_sensitive_prefix_test() {
    assert!(is_chinese_ui_language("zh"));
    assert!(is_chinese_ui_language("zh-CN"));
    assert!(is_chinese_ui_language("zhHans"));
    assert!(!is_chinese_ui_language("en"));
    assert!(!is_chinese_ui_language("ZH"));
    assert!(!is_chinese_ui_language("en-zh"));
}

#[test]
fn every_legacy_section_maps_to_its_manual_anchor() {
    for (id, anchor) in [
        (DocsSectionId::Overview, "ui"),
        (DocsSectionId::Features, "charts"),
        (DocsSectionId::Ai, "ai"),
        (DocsSectionId::Context, "ai"),
        (DocsSectionId::Workflows, "workflow"),
        (DocsSectionId::OpsDashboard, "dashboard"),
        (DocsSectionId::DataSync, "data-sync"),
        (DocsSectionId::DataTransfer, "data-transfer"),
        (DocsSectionId::SchemaDiff, "schema-diff"),
    ] {
        assert_eq!(id.anchor(), anchor);
        assert_eq!(DocsSectionId::parse(id.as_str()), Some(id));
        assert_eq!(
            build_docs_url("en", Some(id.as_str())),
            format!("{DOCS_BASE_EN}#{anchor}")
        );
    }
}

#[test]
fn a_known_section_is_trimmed_before_lookup() {
    assert_eq!(
        build_docs_url("zh-CN", Some("  dataSync  ")),
        format!("{DOCS_BASE_ZH}#data-sync")
    );
}

#[test]
fn unknown_blank_and_absent_sections_return_the_bare_base() {
    for section in [
        None,
        Some(""),
        Some("   "),
        Some("unknown"),
        Some("datasync"),
        Some("OVERVIEW"),
    ] {
        assert_eq!(build_docs_url("en", section), DOCS_BASE_EN, "{section:?}");
        assert_eq!(build_docs_url("zh", section), DOCS_BASE_ZH, "{section:?}");
    }
}
