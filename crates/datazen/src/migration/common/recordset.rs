//! Shared selection-scope DTOs for Transfer and Sync.
//!
//! Validation and SQL remain domain-specific. Bounds retain exact JSON numbers
//! and strings at the IPC/profile boundary until source column types are known.

use serde_json::Value;

pub type Recordset = datazen_sql::recordset::Recordset<Value, false>;
pub type RecordsetBound = datazen_sql::recordset::RecordsetBound<Value>;
pub type RecordsetTupleRange = datazen_sql::recordset::RecordsetTupleRange<Value, false>;
pub type RecordsetTupleBound = datazen_sql::recordset::RecordsetTupleBound<Value>;

#[cfg(test)]
mod tests;
