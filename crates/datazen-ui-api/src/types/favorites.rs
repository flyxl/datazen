
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteQuery {
    pub id: String,
    pub connection_id: String,
    pub title: String,
    pub sql: String,
    pub created_at: String,
    pub updated_at: Option<String>,
    pub database: Option<String>,
    pub keyword: Option<String>,
    pub folder: Option<String>,
}

#[cfg(test)]
mod tests;
