use std::collections::HashMap;

use crate::types::wapp::WAPP_API_VERSION;

pub const THEME_TOKENS: [&str; 34] = [
    "--c-surface",
    "--c-surface-alt",
    "--c-surface-raised",
    "--c-surface-inset",
    "--c-edge",
    "--c-edge-hi",
    "--c-fg",
    "--c-fg-secondary",
    "--c-fg-muted",
    "--c-accent",
    "--c-accent-2",
    "--c-accent-deep",
    "--c-accent-dim",
    "--c-accent-ring",
    "--c-on-accent",
    "--c-success",
    "--c-warning",
    "--c-danger",
    "--c-query-run",
    "--c-titlebar",
    "--c-titlebar-fg",
    "--c-titlebar-fg-muted",
    "--c-titlebar-hover",
    "--dt-null",
    "--dt-bool",
    "--dt-number",
    "--dt-datetime",
    "--dt-json",
    "--dt-text",
    "--dt-binary",
    "--dt-dirty-border",
    "--dt-dirty-bg",
    "--dt-dirty-mark",
    "--dt-deleted-fg",
];

pub const THEME_SNAPSHOT_VERSION: u32 = WAPP_API_VERSION;

pub const THEME_TOKENS_DOM_GAP: [&str; 2] = [
    "document.documentElement.classList.contains('dark')",
    "getComputedStyle(document.documentElement).getPropertyValue",
];

pub struct ThemeSnapshotInput {
    pub dark: bool,
    pub style: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSnapshot {
    pub v: u32,
    pub dark: bool,
    pub tokens: HashMap<String, String>,
}

pub fn build_theme_snapshot(input: &ThemeSnapshotInput) -> ThemeSnapshot {
    let mut tokens = HashMap::with_capacity(THEME_TOKENS.len());
    for name in THEME_TOKENS.iter() {
        let value = input
            .style
            .get(*name)
            .map(|value| value.trim())
            .unwrap_or("");
        tokens.insert((*name).to_owned(), value.to_owned());
    }
    ThemeSnapshot {
        v: THEME_SNAPSHOT_VERSION,
        dark: input.dark,
        tokens,
    }
}

#[cfg(test)]
mod tests;
