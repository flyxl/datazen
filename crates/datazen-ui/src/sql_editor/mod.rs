//! SQL editing commands and per-tab history shared by the Rune query field and workflow canvas.

mod code_editor;
pub(crate) use code_editor::{completion_overlay, query_canvas_focused, query_panel};
mod code_editor_scroll;
pub(crate) use code_editor_scroll::{reveal_query_byte, QUERY_EDITOR};
pub(crate) mod alias_columns;
pub(crate) mod builtin_snippets;
mod compact_gutter;
mod delete_lines;
pub(crate) mod find_dock;
mod find_paint;
pub(crate) mod format_draft;
mod from_completion;
mod function_completion;
pub(crate) mod goto_line;
mod highlight;
mod indent_more;
mod input;
mod line_comment;
mod literal_cursor;
pub(crate) mod regex_find;
mod regex_paint;
pub(crate) use line_comment::toggle_text_edit_line_comments;
pub(crate) mod bind_params;
mod bracket_pairs;
mod manual_completion;
mod model;
mod navigation;
mod plain_find;
pub(crate) mod select_next_occurrence;
mod select_occurrences;
mod syntax_theme;
mod view;

mod whole_word;
mod whole_word_data;

pub use highlight::highlight_sql;
pub(crate) use highlight::{highlight_code_block, highlight_with_palette};
pub(crate) use input::on_query_key;
pub use input::{on_ime, on_key};
pub(crate) use manual_completion::is_manual_completion_key;
pub(crate) use model::CompletionScope;
pub use model::{Sel, Selection, SqlEditor};
pub(crate) use syntax_theme::SyntaxPalette;
pub(crate) use view::code_block_line_row;
pub use view::{editor_font, panel, plain_panel, EDITOR_SURFACE_WIDTH};
// T200: crate-visible row renderers — the workflow yaml editor mounts the
// same rows the plain panel renders.
pub(crate) use view::query_font_family;
pub use view::{line_row, split_lines};

#[cfg(test)]
mod tests;
