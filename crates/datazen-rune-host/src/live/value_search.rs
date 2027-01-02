//! Live table value search across the authorized attachment.
use super::*;

pub(super) async fn value_search_scan(
    session: &Arc<Mutex<LiveSession>>,
    value: &str,
    mode: &str,
) -> Result<Vec<ValueSearchHit>, String> {
    use datazen::services::value_search::{
        search_table_values, SearchMode, SearchTableValuesRequest,
    };
    let (driver, handle, database) = {
        let session = session.lock().expect("the live session lock");
        if !session.is_open() {
            return Err("the live session is not open".into());
        }
        let database = session
            .database
            .clone()
            .unwrap_or_else(|| local_db::CATALOG.into());
        (
            session.driver.clone().expect("the session driver"),
            session.handle.clone().expect("the session handle"),
            database,
        )
    };
    let mode = match mode {
        "contains" => SearchMode::Contains,
        "notContains" => SearchMode::NotContains,
        "exact" => SearchMode::Exact,
        "prefix" => SearchMode::Prefix,
        "suffix" => SearchMode::Suffix,
        other => return Err(format!("unknown value search mode '{other}'")),
    };
    let tables = driver
        .get_tables(&handle, &database, None)
        .await
        .map_err(|error| error.to_string())?;
    let mut hits = Vec::new();
    for table in &tables {
        let schema = driver
            .get_table_schema(&handle, &table.name, &database, None)
            .await
            .map_err(|error| error.to_string())?;
        for column in &schema.columns {
            let request = SearchTableValuesRequest {
                db_session_id: String::new(),
                table: table.name.clone(),
                columns: vec![column.name.clone()],
                value: value.to_owned(),
                mode: mode.clone(),
                database: Some(database.clone()),
                schema: table.schema.clone(),
            };
            let result = search_table_values(
                driver.as_ref(),
                &handle,
                &database,
                table.schema.as_deref(),
                &request,
            )
            .await
            .map_err(|error| error.to_string())?;
            if result.matches > 0 {
                hits.push(ValueSearchHit {
                    table: table.name.clone(),
                    column: column.name.clone(),
                    matches: result.matches,
                });
            }
        }
    }
    Ok(hits)
}
