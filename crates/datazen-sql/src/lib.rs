//! SQL text and schema contracts shared by clients and drivers.

#[cfg(feature = "schema")]
pub mod er_catalog;
#[cfg(feature = "schema")]
pub mod filters;
#[cfg(feature = "schema")]
pub mod recordset;
#[cfg(feature = "schema")]
pub mod report_rows;
#[cfg(feature = "schema")]
pub mod schema;
#[cfg(feature = "schema")]
pub mod sync;
#[cfg(feature = "schema")]
pub mod table_read;
#[cfg(feature = "schema")]
pub mod transfer;
pub mod sql_split;
pub mod delimited;
