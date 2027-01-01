use super::ExportFormat;

#[test]
fn export_format_spellings_match_the_react_wire_names() {
    assert_eq!(ExportFormat::Json.as_str(), "json");
    assert_eq!(ExportFormat::Markdown.as_str(), "markdown");
    assert_eq!(ExportFormat::Json.extension(), "json");
    assert_eq!(ExportFormat::Markdown.extension(), "md");
    assert_eq!(ExportFormat::Json.mime(), "application/json");
    assert_eq!(ExportFormat::Markdown.mime(), "text/markdown");
}
