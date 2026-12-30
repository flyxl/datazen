//! Native Agent bridge for explicitly selected Workspace App tools.

use std::collections::HashSet;

use datazen::ai::{
    application::{
        ports::DatabaseToolHost,
        tool_bridge::{
            parse_and_validate_arguments, parse_bridge_tool, plugin_tool_definition,
            render_input_template_with_dialect, truncate_bridge_result, BridgeToolDecision,
            BRIDGE_APPROVAL_TIMEOUT,
        },
        tool_loop::AiToolContext,
    },
    ToolCall, ToolDefinition,
};
use datazen::mcp::domain::approval::{
    approval_preview, redacted_approval_arguments, McpApprovalPort,
};
use datazen::mcp::domain::McpApprovalDecision;
use datazen::workspace_apps::{Permission, WappAiTool};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::native_ai_chat_tools::{AgentTurn, AuthorizedPluginCall};
use super::native_ai_write::ReviewHost;

const MAX_PLUGIN_TOOLS: usize = 64;

pub(super) fn definitions(
    host: &ReviewHost,
    target: Option<&super::native_ai_write::Target>,
) -> Vec<ToolDefinition> {
    let Some(target) = target.filter(|target| host.target_is_attached(target)) else {
        return Vec::new();
    };
    let selected = selected_plugin_ids(host.data_dir());
    if selected.is_empty() {
        return Vec::new();
    }
    let Ok(wapps) = crate::wapp_listing::read_ai_manifests(host.data_dir()) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut definitions = Vec::new();
    for wapp in wapps {
        if !selected.contains(&wapp.manifest.id)
            || !wapp.enabled
            || !wapp
                .manifest
                .permissions
                .contains(&Permission::CommandInvoke)
        {
            continue;
        }
        let Some(ai) = wapp.manifest.ai else {
            continue;
        };
        for tool in ai.tools {
            if tool.connection != target.database.connection_id
                || tool
                    .database
                    .as_ref()
                    .is_some_and(|database| database != &target.database.database)
            {
                continue;
            }
            let name = datazen::ai::application::tool_bridge::plugin_tool_name(
                &wapp.manifest.id,
                &tool.name,
            );
            if !seen.insert(name) {
                continue;
            }
            definitions.push(plugin_tool_definition(
                &wapp.manifest.id,
                &tool.name,
                &tool.description,
                &tool.input_schema,
            ));
            if definitions.len() == MAX_PLUGIN_TOOLS {
                return definitions;
            }
        }
    }
    definitions
}

pub(super) async fn authorize(
    turn: &AgentTurn<'_>,
    request_id: &str,
    name: &str,
    raw_arguments: &str,
    cancel: Option<&CancellationToken>,
) -> BridgeToolDecision {
    let Some(datazen::ai::application::tool_bridge::BridgeToolKind::Plugin {
        plugin_id,
        tool_name,
    }) = parse_bridge_tool(name)
    else {
        return denied("This is not a Native plugin tool.");
    };
    let cancel = cancel.unwrap_or(&turn.cancel);
    if cancel.is_cancelled() || turn.cancel.is_cancelled() {
        return BridgeToolDecision::Cancel;
    }
    let Some(target) = turn
        .target
        .as_ref()
        .filter(|target| turn.host.target_is_attached(target))
    else {
        return denied("Plugin tools require an active query target.");
    };
    let Some(tool) = resolve_tool(turn.host, &plugin_id, &tool_name, target).await else {
        return denied("The selected plugin tool is unavailable for the active query target.");
    };
    let arguments = match parse_and_validate_arguments(raw_arguments, &tool.input_schema) {
        Ok(arguments) => arguments,
        Err(_) => return denied("The plugin tool arguments do not match its declared schema."),
    };
    let dialect = template_dialect(turn, &tool.connection).await;
    if render_input(&tool, &arguments, &target.database.database, dialect).is_none() {
        return denied("The plugin tool input template could not be rendered safely.");
    }
    if !tool.read_only {
        let Some(approvals) = turn.approvals.as_ref() else {
            return denied("No Native plugin approval presenter is available.");
        };
        let Some(argument_object) = arguments.as_object() else {
            return denied("The plugin tool arguments could not be reviewed safely.");
        };
        let redacted = redacted_approval_arguments(argument_object);
        let Some(arguments) = redacted.as_object() else {
            return denied("The plugin tool arguments could not be reviewed safely.");
        };
        let preview_input = render_input(&tool, &redacted, &target.database.database, dialect);
        let now = chrono::Utc::now();
        let expires = now
            + chrono::Duration::from_std(BRIDGE_APPROVAL_TIMEOUT)
                .unwrap_or_else(|_| chrono::Duration::minutes(5));
        let request = approval_preview(
            &format!("{request_id}:{}", uuid::Uuid::new_v4()),
            name,
            Some(&tool.connection),
            Some(&target.database.database),
            None,
            preview_input
                .as_ref()
                .and_then(|input| input.get("sql"))
                .and_then(Value::as_str),
            Some(arguments),
            &now.to_rfc3339(),
            &expires.to_rfc3339(),
            BRIDGE_APPROVAL_TIMEOUT.as_millis() as u64,
        );
        let decision = tokio::select! {
            () = cancel.cancelled() => return BridgeToolDecision::Cancel,
            () = turn.cancel.cancelled() => return BridgeToolDecision::Cancel,
            decision = tokio::time::timeout(BRIDGE_APPROVAL_TIMEOUT, approvals.decide(&request)) => {
                match decision {
                    Ok(decision) => decision,
                    Err(_) => McpApprovalDecision::Timeout,
                }
            }
        };
        match decision {
            McpApprovalDecision::AllowOnce => {}
            McpApprovalDecision::Deny => return denied("The plugin call was denied."),
            McpApprovalDecision::Timeout => return BridgeToolDecision::Timeout,
            McpApprovalDecision::Cancel => return BridgeToolDecision::Cancel,
        }
    }
    let key = authorization_key(name, raw_arguments);
    let Ok(mut authorized) = turn.plugin_authorizations.lock() else {
        return denied("Plugin authorization state is unavailable.");
    };
    authorized.insert(
        key,
        AuthorizedPluginCall {
            plugin_id,
            tool,
            arguments,
        },
    );
    BridgeToolDecision::Allow
}

pub(super) async fn execute(
    turn: &AgentTurn<'_>,
    request_id: &str,
    context: &AiToolContext,
    call: &ToolCall,
) -> String {
    if turn.cancel.is_cancelled()
        || context
            .cancel_token
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    {
        return format!("Error: plugin tool `{}` was cancelled", call.name);
    }
    let Some(datazen::ai::application::tool_bridge::BridgeToolKind::Plugin {
        plugin_id,
        tool_name,
    }) = parse_bridge_tool(&call.name)
    else {
        return format!("Error: invalid plugin tool name `{}`", call.name);
    };
    let key = authorization_key(&call.name, &call.arguments);
    let authorized = turn
        .plugin_authorizations
        .lock()
        .ok()
        .and_then(|mut calls| calls.remove(&key));
    let Some(authorized) = authorized else {
        return "Error: this plugin call was not authorized".into();
    };
    if authorized.plugin_id != plugin_id {
        return "Error: plugin identity changed after authorization".into();
    }
    let Some(target) = turn
        .target
        .as_ref()
        .filter(|target| turn.host.target_is_attached(target))
    else {
        return "Error: the active plugin target is no longer attached".into();
    };
    let Some(current) = resolve_tool(turn.host, &plugin_id, &tool_name, target).await else {
        return "Error: the selected plugin tool is no longer available".into();
    };
    if current != authorized.tool {
        return "Error: the selected plugin tool changed after authorization".into();
    }
    let arguments = match parse_and_validate_arguments(&call.arguments, &current.input_schema) {
        Ok(arguments) if arguments == authorized.arguments => arguments,
        _ => return "Error: plugin tool arguments changed after authorization".into(),
    };
    let dialect = template_dialect(turn, &current.connection).await;
    let Some(input) = render_input(&current, &arguments, &target.database.database, dialect) else {
        return "Error: the plugin input template is no longer valid".into();
    };
    let operation = async {
        if current.read_only {
            if current.command != "query" {
                return Err("Read-only plugin tools must use the query command.".to_owned());
            }
            let sql = input["sql"]
                .as_str()
                .ok_or_else(|| "The read-only plugin tool has no SQL query.".to_owned())?;
            let policy = DatabaseToolHost::execution_settings(turn).await;
            datazen::execution::domain::sql_guard::check_sql(sql, true, policy.safe_mode)?;
            let mut input = input;
            policy.apply_result_limit(&mut input);
            DatabaseToolHost::execute_target(turn, &current.connection, "query", input)
                .await
                .map(|result| result.data)
        } else {
            DatabaseToolHost::execute_target(turn, &current.connection, &current.command, input)
                .await
                .map(|result| result.data)
        }
    };
    let context_cancel = context.cancel_token.clone();
    let result = tokio::select! {
        () = turn.cancel.cancelled() => return format!("Error: plugin tool `{}` was cancelled", call.name),
        () = async move {
            if let Some(cancel) = context_cancel {
                cancel.cancelled().await;
            } else {
                std::future::pending::<()>().await;
            }
        } => {
            return format!("Error: plugin tool `{}` was cancelled", call.name);
        }
        result = operation => result,
    };
    match result {
        Ok(value) => {
            let text = serde_json::to_string(&value)
                .unwrap_or_else(|_| "{\"error\":\"result could not be serialized\"}".into());
            let _ = request_id;
            truncate_bridge_result(&text)
        }
        Err(_) => "Error: the plugin tool failed.".into(),
    }
}

async fn resolve_tool(
    host: &ReviewHost,
    plugin_id: &str,
    tool_name: &str,
    target: &super::native_ai_write::Target,
) -> Option<WappAiTool> {
    let selected = selected_plugin_ids(host.data_dir());
    if !selected.iter().any(|id| id == plugin_id) || !host.target_is_attached(target) {
        return None;
    }
    let wapps = crate::wapp_listing::read_ai_manifests(host.data_dir()).ok()?;
    let wapp = wapps.into_iter().find(|wapp| {
        wapp.manifest.id == plugin_id
            && wapp.enabled
            && wapp
                .manifest
                .permissions
                .contains(&Permission::CommandInvoke)
    })?;
    let tools = wapp.manifest.ai?.tools;
    let mut matches = tools.into_iter().filter(|tool| {
        tool.name == tool_name
            && tool.connection == target.database.connection_id
            && tool
                .database
                .as_ref()
                .is_none_or(|database| database == &target.database.database)
    });
    let tool = matches.next()?;
    matches.next().is_none().then_some(tool)
}

fn selected_plugin_ids(data_dir: &std::path::Path) -> Vec<String> {
    let Ok(document) =
        crate::settings::FileSettingsRepository::open(&crate::settings::settings_path(data_dir))
            .strict_document()
    else {
        return Vec::new();
    };
    let Some(rows) = document
        .as_object()
        .and_then(|object| object.get("aiPluginToolIds"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for id in rows.iter().filter_map(Value::as_str) {
        if !id.trim().is_empty() && !ids.iter().any(|seen| seen == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

async fn template_dialect(
    turn: &AgentTurn<'_>,
    connection_id: &str,
) -> datazen::sql_template::SqlTemplateDialect {
    DatabaseToolHost::driver_for_connection(turn, connection_id)
        .await
        .ok()
        .and_then(|driver| driver.sql_literal_dialect())
        .map(Into::into)
        .unwrap_or_default()
}

fn render_input(
    tool: &WappAiTool,
    arguments: &Value,
    active_database: &str,
    dialect: datazen::sql_template::SqlTemplateDialect,
) -> Option<Value> {
    let mut input = render_input_template_with_dialect(&tool.input, arguments, dialect).ok()?;
    let object = input.as_object_mut()?;
    object.insert(
        "database".into(),
        Value::String(
            tool.database
                .as_deref()
                .unwrap_or(active_database)
                .to_owned(),
        ),
    );
    Some(input)
}

fn authorization_key(tool: &str, arguments: &str) -> String {
    format!("{tool}\u{0}{arguments}")
}

fn denied(reason: &str) -> BridgeToolDecision {
    BridgeToolDecision::Deny {
        reason: reason.to_owned(),
    }
}
