//! Shared validation for saved stdio MCP client configurations.
use std::path::Path;

/// Basenames permitted for MCP stdio server spawn (`Command::new`).
const ALLOWED_MCP_COMMANDS: &[&str] = &[
    "node", "nodejs", "npx", "npm", "pnpm", "yarn", "bun", "deno", "python", "python3", "uv",
    "uvx", "ruby", "perl", "sh", "bash", "zsh", "datazen",
];

/// Returns the executable basename (strips directory and `.exe` on Windows).
fn command_basename(cmd: &str) -> &str {
    let base = Path::new(cmd)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(cmd);
    base.strip_suffix(".exe").unwrap_or(base)
}

/// Validates that `cmd` is on the MCP spawn allowlist (deny-by-default).
pub fn validate_mcp_spawn_command(cmd: &str) -> Result<(), String> {
    let base = command_basename(cmd);
    if ALLOWED_MCP_COMMANDS.contains(&base) {
        Ok(())
    } else {
        Err(format!(
            "MCP server command '{cmd}' is not allowed. Permitted executables: {}",
            ALLOWED_MCP_COMMANDS.join(", ")
        ))
    }
}

/// Returns true when `id` matches `^[a-zA-Z0-9_-]+$` (non-empty).
pub fn is_valid_mcp_server_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Validates MCP server id; exported for IPC/tests and mirrored in frontend validation.
pub fn validate_mcp_server_id(id: &str) -> Result<(), String> {
    if is_valid_mcp_server_id(id) {
        Ok(())
    } else {
        Err(format!(
            "Invalid MCP server id '{id}': must match ^[a-zA-Z0-9_-]+$"
        ))
    }
}
