//! SQL highlighting contracts, context menus, formatting and completion.
//! The mounted workspace editor lives in [`crate::sql_editor`].

pub mod completion;
pub mod contracts;
pub mod format_editor_document;
pub mod snippets;
pub mod sql_editor_context_menu;

pub use completion::SqlCompletionDialect;
pub use contracts::{
    resolve_cm_dialect, CmSqlDialect, CompletionQuotePolicy, DdlNavTarget, DroppedTablePayload,
    DroppedTableRef, ExecutionStatus, StructureNavTarget, TableNavTarget,
};
pub use sql_editor_context_menu::toggle_sql_line_comments;
