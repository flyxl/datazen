//! Relation identity and column metadata shared by the table and SQL APIs.

pub use datazen_sql::schema::RelationRef;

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

#[cfg(test)]
mod tests;
