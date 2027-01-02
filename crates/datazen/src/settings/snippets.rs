//! Semantic edits to the existing shared SQL-snippet leaf. Persistence and
//! authentication stay with the owning repository; the caller supplies an
//! exact observed row, never a mutable title/prefix as the write authority.
use super::SqlSnippet;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
pub enum SnippetMutation {
    Add {
        snippet: SqlSnippet,
    },
    Replace {
        expected: SqlSnippet,
        replacement: SqlSnippet,
    },
    Delete {
        expected: SqlSnippet,
    },
}

pub const MAX_SNIPPET_COLLECTION_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetMutationError {
    Invalid,
    InvalidInventory,
    TooLarge,
    Changed,
}

pub fn validate_inventory(rows: &[SqlSnippet]) -> Result<(), SnippetMutationError> {
    let mut ids = BTreeSet::new();
    if rows
        .iter()
        .any(|row| row.id.trim().is_empty() || !ids.insert(row.id.as_str()))
    {
        return Err(SnippetMutationError::InvalidInventory);
    }
    Ok(())
}

// The editor also gives immediate prefix feedback. The persisted operation
// checks the same grammar independently of browser input or driver.
fn valid_prefix(prefix: &str) -> bool {
    let mut bytes = prefix.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'*'))
}

fn validate_change(
    rows: &[SqlSnippet],
    next: &SqlSnippet,
    prior: Option<&SqlSnippet>,
) -> Result<(), SnippetMutationError> {
    if next.id.trim().is_empty() || next.template.trim().is_empty() {
        return Err(SnippetMutationError::Invalid);
    }
    // Keep otherwise unchanged historical prefixes (even unsupported older
    // spellings) editable/deletable. New or renamed prefixes must be valid
    // and not collide with another current custom row.
    if prior.is_none_or(|old| old.prefix != next.prefix)
        && (!valid_prefix(&next.prefix)
            || rows
                .iter()
                .any(|row| row.id != next.id && row.prefix.eq_ignore_ascii_case(&next.prefix)))
    {
        return Err(SnippetMutationError::Invalid);
    }
    Ok(())
}

fn exact_index(rows: &[SqlSnippet], expected: &SqlSnippet) -> Result<usize, SnippetMutationError> {
    rows.iter()
        .position(|row| row.id == expected.id && row == expected)
        .ok_or(SnippetMutationError::Changed)
}

/// Returns true only for an actual mutation. A same-ID/same-content add
/// already present is a semantic no-op (not a permanent replay token or
/// permission to reissue a lost request automatically). All conflicts leave
/// the supplied inventory unchanged.
pub fn apply_snippet_mutation(
    rows: &mut Vec<SqlSnippet>,
    mutation: SnippetMutation,
) -> Result<bool, SnippetMutationError> {
    validate_inventory(rows)?;
    match mutation {
        SnippetMutation::Add { snippet } => {
            if let Some(current) = rows.iter().find(|row| row.id == snippet.id) {
                return if current == &snippet {
                    Ok(false)
                } else {
                    Err(SnippetMutationError::Changed)
                };
            }
            validate_change(rows, &snippet, None)?;
            rows.push(snippet);
        }
        SnippetMutation::Replace {
            expected,
            replacement,
        } => {
            if expected.id != replacement.id {
                return Err(SnippetMutationError::Invalid);
            }
            let index = exact_index(rows, &expected)?;
            if expected == replacement {
                return Ok(false);
            }
            validate_change(rows, &replacement, Some(&expected))?;
            rows[index] = replacement;
        }
        SnippetMutation::Delete { expected } => {
            let index = exact_index(rows, &expected)?;
            rows.remove(index);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
