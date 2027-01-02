
use serde::{Deserialize, Serialize};
use serde_json::Value;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum PagingMode {
        Offset => "offset",
        Keyset => "keyset",
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum KeysetUnavailableReason {
        DriverUnsupported => "driverUnsupported",
        NoStableOrder => "noStableOrder",
        NullableKeyColumn => "nullableKeyColumn",
        NullBoundary => "nullBoundary",
        PredicateUnavailable => "predicateUnavailable",
        NoPaginationClause => "noPaginationClause",
        StaleCursor => "staleCursor",
        NotAdjacent => "notAdjacent",
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CursorValue {
    Null,
    Bool { value: bool },
    Integer { value: i64 },
    Float { value: f64 },
    String { value: String },
    Bytes { value: Vec<u8> },
    Timestamp { value: String },
    Json { value: Value },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderColumn {
    pub column: String,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePagingInfo {
    pub mode: PagingMode,
    pub order_columns: Vec<OrderColumn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_after_key: Option<Vec<CursorValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<KeysetUnavailableReason>,
    pub drift_suspected: bool,
}

#[cfg(test)]
mod tests;
