use crate::result_origin::{direct_table_projection_relation, same_quoted_direct_projection};
use crate::{DatabaseDriver, DriverError, SqlTarget, TableSchema};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, PartialEq, Eq)]
pub struct CommittedExportIdentity {
    provider: String,
    opaque_server_principal: Vec<String>,
}

impl CommittedExportIdentity {
    pub fn from_observed(provider: String, opaque_server_principal: Vec<String>) -> Self {
        Self {
            provider,
            opaque_server_principal,
        }
    }
}

impl std::fmt::Debug for CommittedExportIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CommittedExportIdentity(<redacted>)")
    }
}

pub struct VerifiedSqlUpdateSource {
    pub schema: TableSchema,
    pub relation_sql: String,
}

#[derive(Clone, Copy)]
pub struct VerifiedTableRead<'a> {
    pub target: SqlTarget<'a>,
    pub sql: &'a str,
    pub projected_columns: &'a [String],
    pub expected_schema: &'a TableSchema,
    pub cancelled: &'a AtomicBool,
    pub require_complete_key_domain: bool,
}

impl VerifiedTableRead<'_> {
    pub fn check_cancel(self) -> Result<(), DriverError> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err(DriverError::QueryCancelled)
        } else {
            Ok(())
        }
    }

    pub fn exact_relation(self, driver: &dyn DatabaseDriver) -> Result<String, DriverError> {
        let relation =
            driver.exact_table_read_relation(&self.expected_schema.table_name, self.target)?;
        self.require_exact_projection(driver, &relation)?;
        Ok(relation)
    }

    pub fn require_exact_projection(
        self,
        driver: &dyn DatabaseDriver,
        relation: &str,
    ) -> Result<(), DriverError> {
        let invalid = || {
            DriverError::InvalidConfig(
                "Could not establish an exact direct table projection.".into(),
            )
        };
        if self.projected_columns.is_empty() {
            return Err(invalid());
        }
        let columns = self
            .projected_columns
            .iter()
            .map(|column| driver.quote_ident(column))
            .collect::<Vec<_>>();
        let named = format!("SELECT {} FROM {relation}", columns.join(", "));
        let parsed =
            direct_table_projection_relation(&named, self.projected_columns).ok_or_else(invalid)?;
        if parsed.name != self.expected_schema.table_name
            || (parsed.schema.is_none() && parsed.catalog.is_none())
            || !same_quoted_direct_projection(&named, self.sql)
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn require_schema(self, current: &TableSchema) -> Result<(), DriverError> {
        if same_verified_key_schema(self.expected_schema, current) {
            Ok(())
        } else {
            Err(DriverError::InvalidConfig(
                "The verified table schema changed before or during the read.".into(),
            ))
        }
    }
}

pub fn same_verified_key_schema(before: &TableSchema, after: &TableSchema) -> bool {
    before.table_name == after.table_name
        && before.primary_keys == after.primary_keys
        && before.table_options.supports_consistent_snapshot
            == after.table_options.supports_consistent_snapshot
        && before
            .columns
            .iter()
            .map(|column| {
                (
                    &column.name,
                    &column.data_type,
                    column.nullable,
                    column.is_primary_key,
                )
            })
            .eq(after.columns.iter().map(|column| {
                (
                    &column.name,
                    &column.data_type,
                    column.nullable,
                    column.is_primary_key,
                )
            }))
}
