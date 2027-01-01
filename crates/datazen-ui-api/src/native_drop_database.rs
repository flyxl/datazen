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
mod tests;
