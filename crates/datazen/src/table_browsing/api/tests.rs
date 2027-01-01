mod planning_tests;
mod raw_where_tests;
mod read_journey_tests;
mod sources_and_artifacts_tests;

use super::*;
use datazen_driver_api::mock_driver::{MockDriver, MockDriverOptions};
use datazen_driver_api::{ColumnSchema, TableOptions};
use std::sync::Arc;

fn context() -> RequestContext {
    use crate::shared::id::{ClientInstanceId, OrganizationId, PrincipalId, RequestId};
    RequestContext::new(
        OrganizationId::new("org-1"),
        PrincipalId::new("user-1"),
        None,
        ClientInstanceId::new("client-1"),
        RequestId::new("req-1"),
        None,
    )
}

fn table_context() -> RowChangeTableContext {
    RowChangeTableContext {
        connection_id: "conn-1".into(),
        db_session_id: "session-1".into(),
        driver_type: "postgres".into(),
        database: Some("app".into()),
        schema: None,
        table: "users".into(),
    }
}

fn column(name: &str, data_type: &str, primary: bool) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        data_type: data_type.into(),
        nullable: !primary,
        default_value: None,
        comment: None,
        is_primary_key: primary,
        is_auto_increment: false,
    }
}

fn schema() -> TableSchema {
    TableSchema {
        table_name: "users".into(),
        columns: vec![column("id", "integer", true), column("name", "text", false)],
        primary_keys: vec!["id".into()],
        indexes: vec![],
        foreign_keys: vec![],
        check_constraints: vec![],
        table_options: TableOptions::default(),
    }
}

fn shape<'a>() -> ReadQueryShape<'a> {
    ReadQueryShape {
        page: 0,
        page_size: 10,
        filters: None,
        sorts: None,
        filter_logic: None,
        raw_where: None,
        count_strategy: None,
        default_order_columns: None,
        native_default_order: NativeTableDefaultOrder::Driver,
        after_key: None,
        require_keyset: false,
        cursor_depth: 0,
        skip_count: false,
    }
}

fn driver() -> Arc<MockDriver> {
    MockDriver::new("postgres", MockDriverOptions::default())
}

/// The port must be object-safe: the api takes it as `&dyn`.
#[test]
fn the_port_is_object_safe() {
    fn assert_object_safe<T: Send + Sync + ?Sized>() {}
    assert_object_safe::<dyn TargetCommandRunner>();
}

/// A runner that answers from a script, so the use cases can be driven
/// end to end without a runtime.
struct ScriptedRunner {
    outputs: Vec<Json>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for ScriptedRunner {
    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        _command: &str,
        _input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        Ok(self.outputs.clone())
    }
}

fn schema_output() -> Json {
    json!({
        "kind": "commandResult",
        "data": {"schema": serde_json::to_value(schema()).unwrap()}
    })
}

/// A batch that carries a count puts the count first and the rows second,
/// exactly as the assembled batch would come back.
fn batched_query_output() -> Json {
    json!({
        "kind": "commandResult",
        "data": {"results": [
            {"rows": [[Some(Value::Integer(3))]]},
            {"rows": [[Some(Value::Integer(1)), Some(Value::String("alice".into()))]]}
        ]}
    })
}

fn read_request() -> TableReadRequest {
    TableReadRequest {
        manual_handle: None,
        context: table_context(),
        page: 0,
        page_size: 10,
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

/// A runner that captures the `query` input, so a test can read the
/// statement a read really sent.
struct CapturingRunner {
    outputs: Vec<Json>,
    queries: std::sync::Mutex<Vec<Json>>,
}

#[async_trait::async_trait]
impl TargetCommandRunner for CapturingRunner {
    async fn run(
        &self,
        _context: &RequestContext,
        _binding: &TargetBinding,
        command: &str,
        input: Json,
    ) -> Result<Vec<Json>, ApiError> {
        if command == "query" {
            self.queries.lock().expect("lock").push(input);
        }
        Ok(self.outputs.clone())
    }
}

/// 去掉注释行后的源码（与 target_resolver 的闸门同款）。
fn code_only(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The api surface must not name a host type: no host toolkit, no
/// AppState, no desktop adapter, no runtime facade. The port is the only
/// execution seam. The forbidden words are concatenated so the test's
/// own literals do not trip it.
#[test]
fn the_api_signature_carries_no_host_type() {
    let source = code_only(include_str!("../api.rs"));
    for forbidden in [
        ["tau", "ri"].concat(),
        ["App", "State"].concat(),
        ["Platform", "Adapter"].concat(),
        ["Runtime", "ConnectionUseCases"].concat(),
    ] {
        assert!(
            !source.contains(forbidden.as_str()),
            "api.rs must not reference `{forbidden}` in code"
        );
    }
}
