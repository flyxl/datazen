//! Admit one exact inbound mutation, wait for the native decision, then use
//! the shared MCP batch executor on the same saved connection snapshot.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use datazen::connection::application::ConnectionService;
use datazen::execution::domain::{
    permission::is_tool_listed,
    sql_guard::{check_sql, reject_null_bytes},
};
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::mcp::{
    application::mutation::execute_approved_mutation,
    approval::{approval_preview, McpApprovalDecision, McpApprovalPort},
    policy::McpCallPlan,
    sql_scope::{validate_mutation_scope, SqlScopeDialect},
};
use datazen_driver_api::ConnectionConfig;
use datazen_ui_api::native_approvals::ApprovalEvent;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ContentBlock, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerInfo, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::native_approval_bridge::ApprovalBridge;

use super::{RequestLifetime, Settings};

const TOOL: &str = "query";
const APPROVAL_MS: u64 = 300_000;
const MAX_SQL_BYTES: usize = 8 * 1024;

#[derive(Clone)]
pub(super) struct WriteTool {
    data_dir: PathBuf,
    connections: Arc<ConnectionService>,
    registry: Arc<DriverRegistry>,
    approvals: ApprovalBridge,
    cancel: CancellationToken,
    audit_lock: Arc<Mutex<()>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    connection_id: String,
    sql: String,
}

struct Admission {
    profile: ConnectionConfig,
    fingerprint: [u8; 32],
    dialect: SqlScopeDialect,
    plan: McpCallPlan,
}

impl WriteTool {
    pub(super) fn new(
        data_dir: PathBuf,
        connections: Arc<ConnectionService>,
        registry: Arc<DriverRegistry>,
        approvals: ApprovalBridge,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            data_dir,
            connections,
            registry,
            approvals,
            cancel,
            audit_lock: Arc::default(),
        }
    }

    fn settings(&self) -> Result<Settings, &'static str> {
        let settings = Settings::read(&self.data_dir)?;
        if !settings.mcp_http_enabled || self.cancel.is_cancelled() {
            return Err("The MCP listener is disabled.");
        }
        Ok(settings)
    }

    async fn admit(
        &self,
        args: &WriteArgs,
        settings: &Settings,
    ) -> Result<Admission, &'static str> {
        // Check the outer gate before resolving credentials or revealing that
        // a connection outside scope even exists.
        datazen::mcp::allowlist::ensure_connection_allowed(
            &args.connection_id,
            &settings.mcp_allowed_connection_ids,
        )
        .map_err(|_| "The MCP connection is outside the allowed scope.")?;
        let profile = self
            .connections
            .get(&crate::host_connection_scope(), &args.connection_id)
            .await
            .map_err(|_| "The MCP connection could not be loaded.")?
            .ok_or("The MCP connection could not be loaded.")?;
        crate::live_tunnels::require_direct_native_connection(&profile)?;
        let dialect = SqlScopeDialect::from_driver_id(profile.database_type.as_str())
            .ok_or("The saved connection does not use a supported SQL dialect.")?;
        dialect.verify_single_mutation(&args.sql)?;
        // SQLite's profile database is a sensitive file location; the SQL
        // namespace for this isolated connection is always "main".
        let database = if dialect == SqlScopeDialect::Sqlite {
            Some("main")
        } else {
            profile.database.as_deref()
        };
        let namespace = if dialect.has_namespace_level() {
            profile.schema.as_deref()
        } else {
            None
        };
        let mut scoped = json!({"connection_id": &args.connection_id, "sql": &args.sql});
        if let Some(database) = database {
            scoped["database"] = json!(database);
        }
        if let Some(namespace) = namespace {
            scoped["schema"] = json!(namespace);
        }
        let mut plan = settings
            .policy()
            .evaluate(TOOL, scoped.as_object())
            .map_err(|_| "The statement or its target is blocked by MCP policy.")?;
        if !plan.requires_approval {
            return Err("The MCP query tool accepts one INSERT, UPDATE, or DELETE.");
        }
        let sqlite_scope = ["main".to_owned()];
        let databases =
            if dialect == SqlScopeDialect::Sqlite && settings.mcp_allowed_databases.is_empty() {
                &sqlite_scope[..]
            } else {
                &settings.mcp_allowed_databases
            };
        let namespaces = &settings.mcp_allowed_namespaces;
        if !databases.is_empty() || !namespaces.is_empty() {
            // The PostgreSQL search path can fall back to another schema.
            // Require explicit schema qualifiers when the namespace is a boundary.
            let default_namespace = if namespaces.is_empty() {
                namespace
            } else {
                None
            };
            let targets = validate_mutation_scope(
                &args.sql,
                dialect,
                database,
                default_namespace,
                databases,
                namespaces,
            )
            .map_err(|_| {
                "The statement targets a database or namespace outside the allowed scope."
            })?;
            // Do not treat different quoted identifiers as the same scope.
            let allowed = |targets: &std::collections::BTreeSet<String>, list: &[String]| {
                list.is_empty()
                    || targets.iter().all(|target| {
                        list.iter()
                            .any(|entry| entry.trim() == "*" || entry.trim() == target)
                    })
            };
            if !allowed(&targets.databases, databases) || !allowed(&targets.namespaces, namespaces)
            {
                return Err(
                    "The statement targets a database or namespace outside the allowed scope.",
                );
            }
            plan.database = targets.database_label().or(plan.database);
            plan.namespace = targets.namespace_label().or(plan.namespace);
        }
        if profile.read_only {
            return Err("The saved connection is read-only.");
        }
        check_sql(
            &args.sql,
            profile.read_only,
            settings.safe_mode.unwrap_or(true),
        )
        .map_err(|_| "The statement is blocked by application Safe Mode.")?;
        let fingerprint: [u8; 32] = serde_json::to_vec(&profile)
            .map(|bytes| Sha256::digest(bytes).into())
            .map_err(|_| "Could not verify the MCP connection snapshot.")?;
        Ok(Admission {
            profile,
            fingerprint,
            dialect,
            plan,
        })
    }

    async fn invoke(
        &self,
        args: &WriteArgs,
        context: RequestContext<RoleServer>,
        request_id: &str,
    ) -> Result<u64, &'static str> {
        let request_cancel = context
            .extensions
            .get::<axum::http::request::Parts>()
            .and_then(|parts| parts.extensions.get::<RequestLifetime>())
            .ok_or("The MCP request could not be bound to its transport.")?
            .0
            .clone();
        let settings = self.settings()?;
        let first = self.admit(args, &settings).await?;
        let preview = preview(request_id, args, &first.plan);
        let decision = tokio::select! {
            biased;
            () = self.cancel.cancelled() => McpApprovalDecision::Cancel,
            () = context.ct.cancelled() => McpApprovalDecision::Cancel,
            () = request_cancel.cancelled() => McpApprovalDecision::Cancel,
            decision = self.approvals.decide(&preview) => decision,
        };
        self.audit(request_id, decision.audit_decision(), None)
            .await;
        match decision {
            McpApprovalDecision::Deny => return Err("The user denied this MCP request."),
            McpApprovalDecision::Cancel => return Err("This MCP request was cancelled."),
            McpApprovalDecision::Timeout => return Err("MCP approval expired."),
            McpApprovalDecision::AllowOnce => {}
        }
        let current_settings = self.settings()?;
        if settings != current_settings {
            return Err("MCP policy changed while approval was pending.");
        }
        let current = self.admit(args, &current_settings).await?;
        if current.fingerprint != first.fingerprint {
            return Err("The saved connection changed while approval was pending.");
        }
        let driver = self
            .registry
            .get(&current.profile.database_type)
            .await
            .ok_or("The saved driver is unavailable.")?;
        if context.ct.is_cancelled() || request_cancel.is_cancelled() || self.cancel.is_cancelled()
        {
            return Err("This MCP request was cancelled.");
        }

        execute_approved_mutation(
            &current.profile,
            driver.as_ref(),
            current.dialect,
            &args.sql,
            current_settings.mcp_permission_mode,
            current_settings.safe_mode.unwrap_or(true),
            || {
                !context.ct.is_cancelled()
                    && !request_cancel.is_cancelled()
                    && self
                        .settings()
                        .is_ok_and(|latest| latest == current_settings)
            },
        )
        .await
        .map_err(|_| "The approved MCP statement failed in the database.")
    }

    async fn audit(&self, request_id: &str, decision: &'static str, row_count: Option<u64>) {
        let record = AuditRecord {
            request_id: request_id.to_owned(),
            decision,
            row_count,
            created_at: Utc::now().to_rfc3339(),
        };
        let path = self.data_dir.join("mcp-audit.jsonl");
        let lock = self.audit_lock.clone();
        let persisted = tokio::task::spawn_blocking(move || {
            let _guard = lock.lock().map_err(|_| ())?;
            append_audit(&path, &record)
        })
        .await;
        if !matches!(persisted, Ok(Ok(()))) {
            tracing::warn!(target: "datazen_native_host", "Could not append the native MCP audit record");
            let _ = self.approvals.publish(ApprovalEvent::McpAuditFailed);
        }
    }
}

fn parse_args(arguments: Option<Map<String, Value>>) -> Result<WriteArgs, &'static str> {
    let args: WriteArgs = serde_json::from_value(Value::Object(arguments.unwrap_or_default()))
        .map_err(|_| "Provide connection_id and a single SQL statement.")?;
    if args.connection_id.is_empty()
        || args.connection_id.trim() != args.connection_id
        || args.connection_id.len() > 256
        || args.sql.len() > MAX_SQL_BYTES
    {
        return Err("The MCP connection ID or SQL statement is invalid.");
    }
    reject_null_bytes(&args.sql).map_err(|_| "The MCP SQL statement contains a null byte.")?;
    Ok(args)
}

fn preview(
    request_id: &str,
    args: &WriteArgs,
    plan: &McpCallPlan,
) -> datazen::mcp::approval::McpApprovalRequest {
    let now = Utc::now();
    let expires = now + chrono::Duration::milliseconds(APPROVAL_MS as i64);
    let arguments = json!({"connection_id": &args.connection_id, "sql": &args.sql});
    approval_preview(
        request_id,
        TOOL,
        plan.connection_id.as_deref(),
        plan.database.as_deref(),
        plan.namespace.as_deref(),
        Some(&args.sql),
        arguments.as_object(),
        &now.to_rfc3339(),
        &expires.to_rfc3339(),
        APPROVAL_MS,
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AuditRecord {
    request_id: String,
    decision: &'static str,
    row_count: Option<u64>,
    created_at: String,
}

fn append_audit(path: &std::path::Path, record: &AuditRecord) -> Result<(), ()> {
    use std::io::Write as _;

    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
    }
    let mut file = options.open(path).map_err(|_| ())?;
    if !file.metadata().map_err(|_| ())?.is_file() {
        return Err(());
    }
    let mut line = serde_json::to_vec(record).map_err(|_| ())?;
    line.push(b'\n');
    file.write_all(&line).map_err(|_| ())
}

impl ServerHandler for WriteTool {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("datazen-native", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let settings = self
            .settings()
            .map_err(|message| ErrorData::invalid_request(message, None))?;
        let tools = if is_tool_listed(
            TOOL,
            settings.mcp_permission_mode,
            &settings.mcp_disabled_tools,
        ) {
            vec![Tool::new(
                TOOL,
                "Submit an INSERT, UPDATE, or DELETE for one-time approval in the DataZen window. Uses the saved connection and returns an execution receipt.",
                Arc::new(Map::from_iter([
                    ("type".into(), json!("object")),
                    (
                        "properties".into(),
                        json!({
                            "connection_id": {"type": "string"},
                            "sql": {"type": "string"}
                        }),
                    ),
                    ("required".into(), json!(["connection_id", "sql"])),
                    ("additionalProperties".into(), json!(false)),
                ])),
            )]
        } else {
            Vec::new()
        };
        Ok(ListToolsResult {
            tools,
            next_cursor: None,
            meta: None,
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, ErrorData> {
        if request.name.as_ref() != TOOL {
            return Err(ErrorData::invalid_params("Unknown MCP tool.", None));
        }
        let args = parse_args(request.arguments)
            .map_err(|message| ErrorData::invalid_params(message, None))?;
        let request_id = uuid::Uuid::new_v4().to_string();
        match self.invoke(&args, context, &request_id).await {
            Ok(rows) => {
                self.audit(&request_id, "completed", Some(rows)).await;
                Ok(CallToolResult::structured(
                    json!({"requestId": request_id, "rowCount": rows}),
                ))
            }
            Err(message) => {
                self.audit(&request_id, "rejected", None).await;
                Ok(CallToolResult::error(vec![ContentBlock::text(message)]))
            }
        }
    }
}
