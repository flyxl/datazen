//! Wire contract for drivers advertising collection reads and single-document edits.
//! Connection ownership, authorization and execution stay with the command caller.
use serde_json::{json, Map, Value};

pub const FIND: &str = "find_documents";
pub const MUTATE: &str = "mutate_document";

type Document = Map<String, Value>;

pub struct Collection {
    pub database: String,
    pub collection: String,
}

impl Collection {
    pub fn find(self, filter: Document, pipeline: Option<Vec<Document>>, limit: u32) -> Value {
        let mut input = self.target();
        input["filter"] = Value::Object(filter);
        input["limit"] = limit.into();
        if let Some(stages) = pipeline {
            input["pipeline"] = Value::Array(stages.into_iter().map(Value::Object).collect());
        }
        input
    }

    pub fn insert(self, document: Document) -> Value {
        let mut input = self.target();
        input["action"] = "insert".into();
        input["document"] = Value::Object(document);
        input
    }

    pub fn update(self, id: Value, fields: Document) -> Value {
        let mut input = self.target();
        input["action"] = "update".into();
        input["id"] = id;
        input["document"] = Value::Object(fields);
        input
    }

    pub fn delete(self, id: Value) -> Value {
        let mut input = self.target();
        input["action"] = "delete".into();
        input["id"] = id;
        input
    }

    fn target(self) -> Value {
        json!({ "database": self.database, "collection": self.collection })
    }
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub fn parse_page(mut result: Value) -> Result<Page, &'static str> {
    let mut take = |key: &str| result.get_mut(key).map(Value::take).unwrap_or_default();
    let columns = serde_json::from_value(take("columns"))
        .map_err(|_| "The driver returned invalid document columns.")?;
    let rows = serde_json::from_value(take("rows"))
        .map_err(|_| "The driver returned invalid document rows.")?;
    Ok(Page { columns, rows })
}
