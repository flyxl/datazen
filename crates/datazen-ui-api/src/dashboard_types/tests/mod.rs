use super::*;

mod compatibility;
mod displays;
mod monitoring;

// No React test suite backs this file — these tests are the port's
// own pins: every literal table, the constants, the display-vs-wire
// split in motion, and the required-key contract.

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or_else(|error| panic!("wire encode failed: {error}"))
}
