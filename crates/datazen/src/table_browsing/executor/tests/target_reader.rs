//! Test transport for the exact target read, with the real driver's command
//! shapes rather than parsing results in the assertion code.

use crate::execution::target::{ExecutionTarget, NamespaceTarget, ObjectTarget};
use crate::shared::{
    context::RequestContext,
    error::{ApiError, ApiErrorCode},
    id::{ClientInstanceId, ConnectionId, Counter, OrganizationId, PrincipalId, RequestId},
};
use crate::table_browsing::api::{
    read_table_page, TableReadError, TableReadRequest, TargetBinding, TargetCommandRunner,
};
use crate::table_editing::change_set::RowChangeTableContext;
use datazen_driver_api::{
    mock_driver::{MockDriver, MockDriverOptions},
    ConnectionHandle, DatabaseDriver, DriverError, TableDataResult, TableSchema,
};
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};

pub(super) struct TargetReadFixture {
    driver: Arc<MockDriver>,
    batches: Mutex<Vec<Vec<String>>>,
}

impl TargetReadFixture {
    pub(super) fn new(mut options: MockDriverOptions) -> Self {
        // The previous direct executor read get_columns. The scoped reader
        // consumes the catalog schema: publish the same columns and actual key.
        options.table_schema = Some(TableSchema {
            table_name: "users".into(),
            columns: options.columns.clone(),
            primary_keys: options.primary_keys.clone(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            check_constraints: Vec::new(),
            table_options: Default::default(),
        });
        Self {
            driver: MockDriver::new("postgres", options),
            batches: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn driver(&self) -> &MockDriver {
        self.driver.as_ref()
    }

    pub(super) fn batches(&self) -> Vec<Vec<String>> {
        self.batches.lock().expect("fixture batches").clone()
    }

    pub(super) fn request(&self) -> TableReadRequest {
        TableReadRequest {
            manual_handle: None,
            context: RowChangeTableContext {
                connection_id: "conn1".into(),
                db_session_id: "session1".into(),
                driver_type: self.driver.driver_type(),
                database: Some("db1".into()),
                schema: None,
                table: "users".into(),
            },
            page: 0,
            page_size: 50,
            filters: None,
            sorts: None,
            skip_count: None,
            filter_logic: None,
            raw_where: None,
            count_strategy: None,
            default_order_columns: None,
            after_key: None,
            require_keyset: None,
            cursor_depth: None,
        }
    }

    pub(super) async fn read(
        &self,
        request: TableReadRequest,
    ) -> Result<TableDataResult, TableReadError> {
        read_table_page(
            self.driver.as_ref(),
            request,
            Counter::new(7),
            RequestContext::new(
                OrganizationId::new("fixture-org"),
                PrincipalId::new("fixture-reader"),
                None,
                ClientInstanceId::new("fixture-client"),
                RequestId::new("fixture-request"),
                None,
            ),
            self,
        )
        .await
    }
}

#[async_trait::async_trait]
impl TargetCommandRunner for TargetReadFixture {
    async fn run(
        &self,
        context: &RequestContext,
        binding: &TargetBinding,
        command: &str,
        mut input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        let target = ExecutionTarget::new(
            ConnectionId::new("conn1"),
            NamespaceTarget::new(Some("db1".into()), None, None, Vec::new()),
        )
        .with_object(ObjectTarget::new("table", "users"));
        if binding.target != target
            || binding.revision != Counter::new(7)
            || binding.manual_handle.is_some()
            || context.organization_id != OrganizationId::new("fixture-org")
        {
            return Err(ApiError::new(
                ApiErrorCode::TargetConflict,
                "unexpected fixture target",
            ));
        }
        let handle = ConnectionHandle {
            id: "h1".into(),
            pool_id: "p1".into(),
        };
        let invalid = |message| ApiError::new(ApiErrorCode::InvalidArgument, message);
        let unavailable =
            |error: DriverError| ApiError::new(ApiErrorCode::ServiceUnavailable, error.to_string());
        match command {
            "get_table_schema" => {
                let result = self
                    .driver
                    .execute_command(&handle, command, input)
                    .await
                    .map_err(unavailable)?;
                Ok(vec![
                    json!({ "kind": "commandResult", "data": result.data }),
                ])
            }
            "query" => {
                let sql = input["sql"]
                    .as_str()
                    .ok_or_else(|| invalid("fixture query has no SQL"))?;
                let mut scanner = self.driver.new_sql_scanner();
                let mut statements = scanner.push(sql);
                statements.extend(scanner.finish());
                if statements.is_empty() {
                    return Err(invalid("fixture query is empty"));
                }
                self.batches
                    .lock()
                    .expect("fixture batches")
                    .push(statements.clone());
                let mut results = Vec::with_capacity(statements.len());
                // MockDriver's multi-query API answers one statement. Capture
                // the actual batch, then collate the real command replies.
                for statement in statements {
                    input["sql"] = Json::String(statement);
                    let mut result = self
                        .driver
                        .execute_command(&handle, command, input.clone())
                        .await
                        .map_err(unavailable)?;
                    let single = result.data["results"]
                        .as_array_mut()
                        .filter(|items| items.len() == 1)
                        .ok_or_else(|| invalid("fixture driver did not answer one statement"))?;
                    results.append(single);
                }
                Ok(vec![
                    json!({ "kind": "commandResult", "data": { "results": results } }),
                ])
            }
            _ => Err(invalid("unexpected fixture command")),
        }
    }
}
