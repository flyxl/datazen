//! Built-in SQL snippets and the item type used by the editor.

/// `snippets/types.ts` (T370): the `SqlSnippetItem` contract.
pub mod types;

/// `snippets/builtinSnippets.ts` (T347): the built-in library.
pub mod builtin;

#[allow(unused_imports)]
pub use builtin::builtin_sql_snippets;
#[allow(unused_imports)]
pub use types::SqlSnippetItem;
