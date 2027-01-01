use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}

#[test]
fn count_strategy_keeps_the_react_literals() {
    let table = [
        (CountStrategy::Exact, "exact"),
        (CountStrategy::Estimated, "estimated"),
        (CountStrategy::Unsupported, "unsupported"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: CountStrategy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(encode(&value), serde_json::json!(literal));
    }
}
