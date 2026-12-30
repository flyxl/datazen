use datazen_ui::views::format_context_path;

#[test]
fn context_path_rules_match_react() {
    assert_eq!(
        format_context_path("Local", Some("app"), Some("public")),
        "Local.app.public"
    );
    assert_eq!(format_context_path("Local", None, None), "Local");
}

#[test]
fn audit_context_path_uses_react_dot_separator_and_trims() {
    assert_eq!(
        format_context_path("Local PG", Some("app"), Some("public")),
        "Local PG.app.public",
        "React joins the breadcrumb with a dot"
    );
    assert_eq!(
        format_context_path("Redis", Some("  "), None),
        "Redis",
        "React trims a whitespace-only part away"
    );
    assert_eq!(
        format_context_path("Local MySQL", Some("app"), None),
        "Local MySQL.app"
    );
}
