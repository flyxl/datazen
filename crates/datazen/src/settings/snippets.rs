//! Semantic edits to the existing shared SQL-snippet leaf. Persistence and
//! authentication stay with the owning repository; the caller supplies an
//! exact observed row, never a mutable title/prefix as the write authority.
use super::SqlSnippet;
use datazen_domain_contracts::snippets::{
    is_builtin_snippet_prefix, unique_snippet_ids, valid_settings_prefix,
};

pub use datazen_domain_contracts::snippets::SnippetMutation;

pub const MAX_SNIPPET_COLLECTION_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetMutationError {
    Invalid,
    InvalidInventory,
    TooLarge,
    Changed,
}

pub fn validate_inventory(rows: &[SqlSnippet]) -> Result<(), SnippetMutationError> {
    unique_snippet_ids(rows)
        .map(|_| ())
        .ok_or(SnippetMutationError::InvalidInventory)
}

// The editor also gives immediate prefix feedback. The persisted operation
// checks the same grammar independently of browser input or driver.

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
        && (!valid_settings_prefix(&next.prefix)
            || is_builtin_snippet_prefix(&next.prefix)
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
