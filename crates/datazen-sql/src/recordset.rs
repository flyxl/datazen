//! Shared, bounded source-selection contract. SQL/driver-specific validation
//! and execution remain in the migration domains.

use serde::{Deserialize, Serialize};

/// A bounded source selection, never a resumable checkpoint.
/// `FULL` preserves the two existing JSON protocols: `false` omits
/// absent fields, `true` writes explicit null. The value layout is the same.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recordset<V, const FULL: bool> {
    /// Scalar source column; each domain validates defaults and eligibility.
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub order_by: Option<String>,
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub start: Option<RecordsetBound<V>>,
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub end: Option<RecordsetBound<V>>,
    /// Complete composite primary-key range.
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub tuple_range: Option<RecordsetTupleRange<V, FULL>>,
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub limit: Option<u64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetBound<V> {
    pub value: V,
    #[serde(default = "inclusive")]
    pub inclusive: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetTupleRange<V, const FULL: bool> {
    /// Must match the complete source primary key in declared order.
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub start: Option<RecordsetTupleBound<V>>,
    #[serde(default, skip_serializing_if = "omit_none::<FULL, _>")]
    pub end: Option<RecordsetTupleBound<V>>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordsetTupleBound<V> {
    pub values: Vec<V>,
    #[serde(default = "inclusive")]
    pub inclusive: bool,
}
fn inclusive() -> bool {
    true
}
fn omit_none<const FULL: bool, T>(value: &Option<T>) -> bool {
    !FULL && value.is_none()
}

// Only the compile-time serialization policy changes. Move all existing
// domain values and allocations; there is no JSON or scalar conversion.
impl<V, const FULL: bool> Recordset<V, FULL> {
    pub fn with_wire<const NEXT: bool>(self) -> Recordset<V, NEXT> {
        Recordset {
            order_by: self.order_by,
            start: self.start,
            end: self.end,
            tuple_range: self.tuple_range.map(|r| RecordsetTupleRange {
                columns: r.columns,
                start: r.start,
                end: r.end,
            }),
            limit: self.limit,
        }
    }
}
