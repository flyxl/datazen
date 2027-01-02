use super::*;
use serde_json::json;

fn assert_cell(old: &Option<Value>, new: &Option<Value>) {
    assert_eq!(old, new);
    match (old, new) {
        (Some(Value::Float(old)), Some(Value::Float(new))) => {
            assert_eq!(old.to_bits(), new.to_bits());
        }
        (Some(Value::Json(old)), Some(Value::Json(new))) => {
            assert_eq!(
                serde_json::to_vec(old).unwrap(),
                serde_json::to_vec(new).unwrap()
            );
        }
        (Some(old), Some(new)) => {
            assert_eq!(std::mem::discriminant(old), std::mem::discriminant(new));
        }
        (None, None) => {}
        _ => panic!("nullability changed"),
    }
}

fn equal_to_serde(input: Json) {
    let old = serde_json::from_value::<ResultChunk>(input.clone()).ok();
    let new = decode_result_chunk(input);
    match (old, new) {
        (None, None) => {}
        (Some(old), Some(new)) => {
            assert_eq!(old.statement_index, new.statement_index);
            assert_eq!(old.sql, new.sql);
            assert_eq!(old.rows_affected, new.rows_affected);
            assert_eq!(old.rows.len(), new.rows.len());
            for (old, new) in old.rows.iter().zip(&new.rows) {
                assert_eq!(old.len(), new.len());
                for (old, new) in old.iter().zip(new) {
                    assert_cell(old, new);
                }
            }
            assert_eq!(
                serde_json::to_vec(&old).unwrap(),
                serde_json::to_vec(&new).unwrap()
            );
        }
        _ => panic!("ResultChunk acceptance changed"),
    }
}

#[test]
fn owned_result_chunk_matches_driver_serde_for_scalar_and_compound_rows() {
    let rows = json!([
        [null, false, true, "", "备注", i64::MIN, i64::MAX, u64::MAX,
         -0.0, 1.25, 1e200, [], [0, 255], [256], {"nested": [1, null, {"x": -0.0}]}],
        [], [1, 2, 3], [null, "2026-01-01T00:00:00Z"]
    ]);
    for affected in [Json::Null, json!(0), json!(u64::MAX)] {
        equal_to_serde(
            json!({"kind":"rows", "statementIndex":7, "sql":" SELECT 1 ",
                              "rows": rows, "rowsAffected": affected, "ignored":{"a":1}}),
        );
        equal_to_serde(json!([7, " SELECT 1 ", rows, affected]));
    }
    equal_to_serde(json!({"statementIndex":0, "sql":"SELECT 0", "rows":[]}));
}

#[test]
fn owned_result_chunk_keeps_original_malformed_and_legacy_acceptance() {
    let valid = json!({"kind":"rows", "statementIndex":0, "sql":"SELECT 1", "rows":[[1]], "rowsAffected":null});
    for field in ["statementIndex", "sql", "rows", "rowsAffected", "kind"] {
        let mut missing = valid.clone();
        missing.as_object_mut().unwrap().remove(field);
        equal_to_serde(missing);
        for malformed in [
            Json::Null,
            json!("x"),
            json!(-1),
            json!(2.5),
            json!(true),
            json!([]),
            json!({}),
            json!([null]),
            json!([[null]]),
        ] {
            let mut input = valid.clone();
            input[field] = malformed;
            equal_to_serde(input);
        }
    }
    for input in [
        Json::Null,
        json!(false),
        json!(1),
        json!("x"),
        json!([]),
        json!({}),
        json!([0, "SELECT 1", [[1]]]),
        json!([0, "SELECT 1", [[1]], 0, "extra"]),
        json!([0, "SELECT 1", [null], null]),
        json!([0, "SELECT 1", [], null]),
    ] {
        equal_to_serde(input);
    }
}
