//! Relation identity and column metadata shared by the table and SQL APIs.

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct RelationRef {
    pub database: String,
    pub schema: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationColumn {
    pub name: String,
    pub data_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationColumns {
    pub relation: RelationRef,
    pub columns: Vec<RelationColumn>,
}

pub struct ReadColumnsRow {
    pub status_ok: bool,
    pub value: RelationColumns,
}
