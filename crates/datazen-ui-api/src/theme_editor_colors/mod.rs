//! Color presets used by the Rune SQL editor, preview and code blocks.
mod presets;

#[cfg(test)]
mod tests;

pub use presets::{is_sql_syntax_theme_id, Palette, SqlSyntaxPreset, SQL_SYNTAX_PRESETS};
