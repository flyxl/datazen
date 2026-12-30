//! Format the breadcrumb for the active workspace panel.
pub fn format_context_path(
    connection_name: &str,
    database: Option<&str>,
    schema: Option<&str>,
) -> String {
    let mut parts = vec![connection_name];
    parts.extend(
        [database, schema]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|part| !part.is_empty()),
    );
    parts.join(".")
}
