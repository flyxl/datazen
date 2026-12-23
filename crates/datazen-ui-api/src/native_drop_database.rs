//! Shared target selection for the destructive Native database action.

/// Select the next safe database after dropping `dropping`, matching the
/// React navigator's fallback order: PostgreSQL maintenance database, then
/// configured database, then the first remaining catalog entry.
pub fn resolve_fallback(
    databases: &[String],
    dropping: &str,
    configured_database: Option<&str>,
) -> Option<String> {
    if databases.iter().any(|database| database == "postgres") && dropping != "postgres" {
        return Some("postgres".to_owned());
    }
    if let Some(configured) = configured_database
        .map(str::trim)
        .filter(|database| !database.is_empty() && *database != dropping)
        .filter(|configured| databases.iter().any(|database| database == *configured))
    {
        return Some(configured.to_owned());
    }
    databases
        .iter()
        .find(|database| database.as_str() != dropping)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::resolve_fallback;

    #[test]
    fn chooses_postgres_then_configured_then_first_available() {
        let databases = vec!["app".into(), "postgres".into(), "analytics".into()];
        assert_eq!(
            resolve_fallback(&databases, "app", Some("analytics")),
            Some("postgres".into())
        );
        assert_eq!(
            resolve_fallback(&databases, "postgres", Some("app")),
            Some("app".into())
        );
        assert_eq!(
            resolve_fallback(&databases, "app", None),
            Some("postgres".into())
        );
    }

    #[test]
    fn returns_none_when_no_other_catalog_database_exists() {
        assert_eq!(resolve_fallback(&["only".into()], "only", None), None);
    }
}
