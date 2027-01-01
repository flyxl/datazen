//! SQL text and schema contracts shared by clients and drivers.

#[cfg(feature = "schema")]
pub mod filters;
#[cfg(feature = "schema")]
pub mod recordset;
#[cfg(feature = "schema")]
pub mod schema;
pub mod sql_split;
