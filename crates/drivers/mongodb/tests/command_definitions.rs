//! Driver Command API wiring for MongoDB (no live server).

use datazen_driver_api::DatabaseDriver;
use datazen_driver_mongodb::MongodbDriver;

#[test]
fn command_definitions_include_json_query_commands() {
    let ids: Vec<String> = MongodbDriver::new()
        .command_definitions()
        .into_iter()
        .map(|d| d.id)
        .collect();
    for id in ["query", "execute", "query_stream"] {
        assert!(ids.contains(&id.to_string()), "missing command {id}");
    }
}

#[test]
fn collection_browser_requests_match_the_registered_access_and_input_schemas() {
    use datazen_driver_api::{
        check_command_access, documents, validate_command_input, CommandAccessLevel,
    };
    use serde_json::{json, Map};

    let definitions = MongodbDriver::new().command_definitions();
    let target = || documents::Collection {
        database: "accounts".into(),
        collection: "orders".into(),
    };
    let find = definitions
        .iter()
        .find(|d| d.id == documents::FIND)
        .unwrap();
    assert_eq!(find.id, "find_documents");
    check_command_access(find, CommandAccessLevel::Read).unwrap();
    let query = target().find(Map::new(), None, 50);
    assert_eq!(
        query,
        json!({"database": "accounts", "collection": "orders", "filter": {}, "limit": 50})
    );
    validate_command_input(find, &query).unwrap();
    let stages = vec![Map::from_iter([("$limit".into(), json!(2))])];
    let aggregate = target().find(Map::new(), Some(stages), 4);
    assert_eq!(aggregate["pipeline"], json!([{"$limit": 2}]));
    validate_command_input(find, &aggregate).unwrap();

    let write = definitions
        .iter()
        .find(|d| d.id == documents::MUTATE)
        .unwrap();
    assert_eq!(write.id, "mutate_document");
    assert!(check_command_access(write, CommandAccessLevel::Read).is_err());
    check_command_access(write, CommandAccessLevel::HighRisk).unwrap();
    let id = json!({"$oid":"0123456789abcdef01234567"});
    let fields = Map::from_iter([("name".into(), json!("订单"))]);
    for (action, request) in [
        ("insert", target().insert(fields.clone())),
        ("update", target().update(id.clone(), fields)),
        ("delete", target().delete(id.clone())),
    ] {
        validate_command_input(write, &request).unwrap();
        assert_eq!(request["action"], action);
        assert_eq!(request["database"], "accounts");
        assert_eq!(request["collection"], "orders");
        assert_eq!(request.get("id"), (action != "insert").then_some(&id));
        assert_eq!(
            request.get("document"),
            (action != "delete").then_some(&json!({"name": "订单"}))
        );
    }
}

#[test]
fn document_reply_preserves_nested_values_and_redacts_invalid_data() {
    use datazen_driver_api::documents::parse_page;
    use serde_json::json;
    let row = json!({"nested":[null,{"price":12}]});
    let page = parse_page(json!({"columns":["doc"],"rows":[[row]]})).unwrap();
    assert_eq!(page.columns, ["doc"]);
    assert_eq!(page.rows, [vec![row]]);
    for invalid in [json!(null), json!({"columns": {"secret":42}})] {
        assert_eq!(
            parse_page(invalid).unwrap_err(),
            "The driver returned invalid document columns."
        );
    }
    assert_eq!(
        parse_page(json!({"columns":[], "rows":["secret"]})).unwrap_err(),
        "The driver returned invalid document rows."
    );
}
