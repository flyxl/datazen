//! Driver commands for the collection browser, with explicit collection and document identity.
use ::mongodb::bson::{doc, Bson};
use datazen_driver_api::*;

use super::MongodbDriver;

pub(super) fn definitions() -> [DriverCommandDefinition; 2] {
    [
        DriverCommandDefinition {
            id: "find_documents".into(),
            name: "Find documents".into(),
            description: Some("Find or aggregate up to 50 results from an exact collection".into()),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "database": { "type": "string", "minLength": 1 },
                    "collection": { "type": "string", "minLength": 1 },
                    "filter": { "type": "object" },
                    "pipeline": { "type": "array", "items": { "type": "object" } },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                },
                "required": ["database", "collection", "filter"],
                "additionalProperties": false
            }),
            output_schema: None,
            permissions: vec!["driver.query".into()],
            metadata: DriverCommandMetadata::new(CommandCategory::Query, CommandAccessLevel::Read)
                .hide_from_workflow(),
        },
        DriverCommandDefinition {
            id: "mutate_document".into(),
            name: "Change one document".into(),
            description: Some(
                "Insert, update or delete one document in an exact collection".into(),
            ),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "database": {"type": "string", "minLength": 1},
                    "collection": {"type": "string", "minLength": 1},
                    "action": {"type": "string", "enum": ["insert","update","delete"]},
                    "document": {"type": "object"},
                    "id": {}
                },
                "required": ["database", "collection", "action"],
                "additionalProperties": false
            }),
            output_schema: None,
            permissions: vec!["driver.execute".into()],
            metadata: DriverCommandMetadata::new(
                CommandCategory::Query,
                CommandAccessLevel::HighRisk,
            )
            .hide_from_workflow(),
        },
    ]
}

impl MongodbDriver {
    pub(super) async fn find_documents(
        &self,
        handle: &ConnectionHandle,
        input: &serde_json::Value,
    ) -> Result<CommandResult, DriverError> {
        let required_name = |key: &str| {
            input[key]
                .as_str()
                .filter(|name| !name.is_empty())
                .ok_or_else(|| DriverError::InvalidConfig(format!("{key} is required")))
        };
        let filter = input["filter"]
            .as_object()
            .ok_or_else(|| DriverError::InvalidConfig("filter must be a JSON object".into()))?;
        let limit = match input.get("limit") {
            None => 50,
            Some(value) => value
                .as_u64()
                .filter(|limit| (1..=50).contains(limit))
                .ok_or_else(|| {
                    DriverError::InvalidConfig("limit must be between 1 and 50".into())
                })?,
        };
        let mut query = serde_json::json!({
            "database": required_name("database")?,
            "collection": required_name("collection")?,
            "filter": filter,
            "limit": limit,
        });
        if let Some(pipeline) = input.get("pipeline") {
            if !filter.is_empty() {
                return Err(DriverError::InvalidConfig(
                    "Use either a find filter or an aggregation pipeline.".into(),
                ));
            }
            let mut references = Vec::new();
            let pipeline = scoped_pipeline(pipeline, limit, &mut references)?;
            if !references.is_empty() {
                let collections = self
                    .get_tables(handle, required_name("database")?, None)
                    .await?;
                if references
                    .iter()
                    .any(|name| !collections.iter().any(|row| row.name == *name))
                {
                    return Err(DriverError::InvalidConfig(
                        "An aggregation collection is outside the selected database catalog."
                            .into(),
                    ));
                }
            }
            query["pipeline"] = serde_json::Value::Array(pipeline);
        }
        let result = self.query(handle, &query.to_string()).await?;
        Ok(CommandResult::new(serde_json::json!({
            "columns": result.columns.into_iter().map(|column| column.name).collect::<Vec<_>>(),
            "rows": result.rows,
        })))
    }
}

fn scoped_pipeline<'a>(
    pipeline: &'a serde_json::Value,
    limit: u64,
    references: &mut Vec<&'a str>,
) -> Result<Vec<serde_json::Value>, DriverError> {
    let Some(stages) = pipeline
        .as_array()
        .filter(|stages| collection_pipeline(stages, references))
    else {
        return Err(DriverError::InvalidConfig(
            "The aggregation includes a stage outside the supported read-only collection scope."
                .into(),
        ));
    };
    let mut bounded = stages.clone();
    bounded.push(serde_json::json!({ "$limit": limit }));
    Ok(bounded)
}

fn collection_pipeline<'a>(stages: &'a [serde_json::Value], references: &mut Vec<&'a str>) -> bool {
    stages.iter().all(|stage| {
        let Some(stage) = stage.as_object().filter(|stage| stage.len() == 1) else {
            return false;
        };
        stage
            .iter()
            .all(|(operator, options)| match operator.as_str() {
                "$facet" => options.as_object().is_some_and(|facets| {
                    facets.values().all(|pipeline| {
                        pipeline
                            .as_array()
                            .is_some_and(|stages| collection_pipeline(stages, references))
                    })
                }),
                // These stages operate on the current collection's stream.
                "$match" | "$project" | "$group" | "$sort" | "$limit" | "$skip" | "$count"
                | "$addFields" | "$set" | "$unset" | "$unwind" | "$replaceRoot"
                | "$replaceWith" | "$sortByCount" => true,
                "$lookup" | "$graphLookup" => collection_reference(options, "from", references),
                "$unionWith" => {
                    if let Some(name) = options.as_str().filter(|name| !name.is_empty()) {
                        references.push(name);
                        true
                    } else {
                        collection_reference(options, "coll", references)
                    }
                }
                _ => false,
            })
    })
}

fn collection_reference<'a>(
    options: &'a serde_json::Value,
    key: &str,
    references: &mut Vec<&'a str>,
) -> bool {
    let Some(options) = options
        .as_object()
        .filter(|options| !options.contains_key("db"))
    else {
        return false;
    };
    let Some(name) = options
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|name| !name.is_empty())
    else {
        return false;
    };
    references.push(name);
    options.get("pipeline").is_none_or(|pipeline| {
        pipeline
            .as_array()
            .is_some_and(|stages| collection_pipeline(stages, references))
    })
}

impl MongodbDriver {
    pub(super) async fn mutate_document(
        &self,
        handle: &ConnectionHandle,
        input: &serde_json::Value,
    ) -> Result<CommandResult, DriverError> {
        let required_name = |key: &str| {
            input[key]
                .as_str()
                .filter(|name| !name.is_empty())
                .ok_or_else(|| DriverError::InvalidConfig(format!("{key} is required")))
        };
        let action = required_name("action")?;
        let map = self.clients.read().await;
        let pool = Self::get(&map, handle)?;
        if pool.read_only {
            return Err(DriverError::InvalidConfig(
                "The MongoDB connection is read-only.".into(),
            ));
        }
        let collection = Self::collection(
            &pool.client,
            required_name("database")?,
            required_name("collection")?,
        );
        drop(map);
        let parse_document = || {
            let document = input["document"].as_object().ok_or_else(|| {
                DriverError::InvalidConfig("document must be a JSON object".into())
            })?;
            let bson = Bson::try_from(serde_json::Value::Object(document.clone()))
                .map_err(|_| DriverError::InvalidConfig("invalid extended JSON document".into()))?;
            match bson {
                Bson::Document(document) => Ok(document),
                _ => Err(DriverError::InvalidConfig(
                    "document must be a JSON object".into(),
                )),
            }
        };
        let filter = || {
            let id = input
                .get("id")
                .filter(|id| !id.is_null())
                .ok_or_else(|| DriverError::InvalidConfig("document ID is required".into()))?;
            let id = Bson::try_from(id.clone()).map_err(|_| {
                DriverError::InvalidConfig("invalid extended JSON document ID".into())
            })?;
            Ok(doc! { "_id": { "$eq": id } })
        };
        let driver_error =
            |error: ::mongodb::error::Error| DriverError::QueryFailed(error.to_string());
        match action {
            "insert" => {
                collection
                    .insert_one(parse_document()?)
                    .await
                    .map_err(driver_error)?;
            }
            "update" => {
                let mut fields = parse_document()?;
                fields.remove("_id");
                let result = collection
                    .update_one(filter()?, doc! { "$set": fields })
                    .await
                    .map_err(driver_error)?;
                if result.matched_count == 0 {
                    return Err(DriverError::QueryFailed(
                        "The selected document no longer exists".into(),
                    ));
                }
            }
            "delete" => {
                let result = collection
                    .delete_one(filter()?)
                    .await
                    .map_err(driver_error)?;
                if result.deleted_count == 0 {
                    return Err(DriverError::QueryFailed(
                        "The selected document no longer exists".into(),
                    ));
                }
            }
            _ => {
                return Err(DriverError::InvalidConfig(
                    "unsupported document action".into(),
                ));
            }
        }
        Ok(CommandResult::new(serde_json::json!({ "ok": true })))
    }
}

#[cfg(test)]
mod tests {
    use super::scoped_pipeline;
    use serde_json::json;

    #[tokio::test]
    async fn document_mutations_refuse_a_read_only_pool() {
        use super::{ConnectionHandle, DriverError, MongodbDriver};

        let driver = MongodbDriver::new();
        let pool_id = "read-only-mongo".to_owned();
        driver.clients.write().await.insert(
            pool_id.clone(),
            super::super::MongoClientPool {
                client: ::mongodb::Client::with_uri_str("mongodb://127.0.0.1:1/")
                    .await
                    .expect("construct a client without opening a connection"),
                database: Some("app".into()),
                read_only: true,
            },
        );
        let handle = ConnectionHandle {
            id: pool_id.clone(),
            pool_id,
        };
        let input = json!({
            "action": "insert", "database": "app", "collection": "orders", "document": {}
        });
        let result = driver.mutate_document(&handle, &input).await;
        assert!(matches!(result, Err(DriverError::InvalidConfig(message))
            if message.contains("read-only")));
    }

    #[test]
    fn scopes_facet_branches_before_reaching_mongodb() {
        let stage = json!({
            "$facet": {"paid": [{"$match": {"state": "paid"}}, {"$count": "count"}]}
        });
        assert_eq!(
            scoped_pipeline(&json!([stage.clone()]), 5, &mut Vec::new()).expect("read-only facet"),
            vec![stage, json!({"$limit": 5})]
        );

        let lookup = json!([{"$facet": {"branch": [
            {"$lookup": {"from": "customers", "pipeline": [
                {"$unionWith": {"coll":"archived_customers","pipeline":[{"$limit":1}]}}
            ], "as": "joined"}}
        ]}}]);
        let mut references = Vec::new();
        assert!(scoped_pipeline(&lookup, 5, &mut references).is_ok());
        assert_eq!(references, ["customers", "archived_customers"]);

        for forbidden in [
            json!({"$out": "output"}),
            json!({"$merge": "output"}),
            json!({"$lookup": {"from": {"db":"another_db","coll":"orders"}, "as": "joined"}}),
        ] {
            let pipeline = json!([{"$facet": {"branch": [{"$facet": {"nested": [forbidden]}}]}}]);
            assert!(scoped_pipeline(&pipeline, 5, &mut Vec::new()).is_err());
        }
    }
}
