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
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relation_ref_uses_the_shared_literal_wire_contract() {
        let wire = json!({"database":"a", "schema":"real.public", "name":"t.with.dot"});
        let relation: datazen_sql::schema::RelationRef =
            serde_json::from_value::<RelationRef>(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(relation).unwrap(), wire);
        let no_schema = json!({"database":"main", "schema":null, "name":"t.with.dot"});
        let relation: RelationRef = serde_json::from_value(no_schema.clone()).unwrap();
        assert_eq!(serde_json::to_value(relation).unwrap(), no_schema);
    }
}
