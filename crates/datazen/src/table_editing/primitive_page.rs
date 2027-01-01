//! Exact primitive identity for edits copied across a current typed table page.
//! The caller must already own the driver-typed read and its physical
//! attachment. This borrows that page; it never reconstructs identity from
//! painted strings, creates a second row matrix, or authorizes a connection.
use super::{PendingRowChange, TableEditingError};
use datazen_driver_api::Value;
use std::collections::{BTreeMap, HashSet};

const UNPROVEN: &str = "The current typed table page cannot prove the selected edit identities. Reload the table and try again.";
const UNSUPPORTED: &str = "This copied edit requires original TEXT values and proven primary keys. Commit other kinds of changes separately.";

fn refusal(message: &str) -> TableEditingError {
    TableEditingError::Validation(message.to_owned())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Primitive<'a> {
    Integer(i64),
    Bool(bool),
    Text(&'a str),
}

impl<'a> Primitive<'a> {
    fn from_driver(cell: &'a Option<Value>, declared_type: &str) -> Option<Self> {
        match cell.as_ref()? {
            Value::Integer(value) => Some(Self::Integer(*value)),
            Value::Bool(value) => Some(Self::Bool(*value)),
            // Older drivers also represent decimal, timestamp and unsafe
            // integers as String. Their declarations cannot confer TEXT proof.
            Value::String(value) if ordinary_sql_text(declared_type) => Some(Self::Text(value)),
            _ => None,
        }
    }

    fn matches_painted(self, text: &str) -> bool {
        match self {
            Self::Integer(value) => value.to_string() == text,
            Self::Bool(value) => text == if value { "true" } else { "false" },
            Self::Text(value) => value == text,
        }
    }

    fn kind(self) -> u8 {
        match self {
            Self::Integer(_) => 0,
            Self::Bool(_) => 1,
            Self::Text(_) => 2,
        }
    }

    fn owned(self) -> Value {
        match self {
            Self::Integer(value) => Value::Integer(value),
            Self::Bool(value) => Value::Bool(value),
            Self::Text(value) => Value::String(value.to_owned()),
        }
    }
}

/// A conservative, driver-independent set of ordinary SQL text declarations.
/// This is a refusal gate, not a classifier of arbitrary driver values.
fn ordinary_sql_text(declaration: &str) -> bool {
    let declaration = declaration.trim();
    let base = match declaration.split_once('(') {
        Some((name, width)) => {
            let Some(width) = width.strip_suffix(')') else {
                return false;
            };
            let width = width.trim();
            if width.is_empty() || !width.bytes().all(|byte| byte.is_ascii_digit()) {
                return false;
            }
            name.trim()
        }
        None => declaration,
    };
    ["TEXT", "VARCHAR", "CHARACTER VARYING", "CHAR", "CHARACTER"]
        .iter()
        .any(|name| base.eq_ignore_ascii_case(name))
}

/// A checked view of the exact primary-key columns and complete loaded rows.
/// No page data is copied; only the ordinal list is owned by this view.
pub struct PrimitivePageIdentity<'a> {
    headers: &'a [String],
    declarations: &'a [String],
    rows: &'a [Vec<Option<Value>>],
    keys: Vec<usize>,
}

impl<'a> PrimitivePageIdentity<'a> {
    pub fn prove(
        headers: &'a [String],
        declarations: &'a [String],
        primary_keys: &[String],
        rows: &'a [Vec<Option<Value>>],
    ) -> Option<Self> {
        if rows.is_empty()
            || primary_keys.is_empty()
            || headers.len() != declarations.len()
            || headers.iter().collect::<HashSet<_>>().len() != headers.len()
            || rows.iter().any(|row| row.len() != headers.len())
        {
            return None;
        }
        let keys: Vec<_> = primary_keys
            .iter()
            .map(|key| headers.iter().position(|name| name == key))
            .collect::<Option<_>>()?;
        if keys.iter().copied().collect::<HashSet<_>>().len() != keys.len() {
            return None;
        }
        let identity = |row: &'a [Option<Value>]| {
            keys.iter()
                .map(|&index| Primitive::from_driver(&row[index], &declarations[index]))
                .collect::<Option<Vec<_>>>()
        };
        let first = identity(rows.first()?)?;
        let mut seen = HashSet::with_capacity(rows.len());
        for row in rows {
            let values = identity(row)?;
            // Dynamic mixed types are not a stable lexical/binding identity.
            if values
                .iter()
                .zip(&first)
                .any(|(value, first)| value.kind() != first.kind())
                || !seen.insert(values)
            {
                return None;
            }
        }
        Some(Self {
            headers,
            declarations,
            rows,
            keys,
        })
    }

    /// Verify the UI's ordinal/name/raw evidence against the retained actual
    /// driver row, then build the existing Core change-set type. This checks
    /// the read snapshot, not a live non-PK original compare-and-swap.
    pub fn text_change(
        &self,
        row: usize,
        identity: &[(String, String)],
        changes: &[(String, Option<String>, Option<String>)],
    ) -> Result<PendingRowChange, TableEditingError> {
        let actual = self.rows.get(row).ok_or_else(|| refusal(UNPROVEN))?;
        if identity.len() != self.keys.len() || changes.is_empty() {
            return Err(refusal(UNPROVEN));
        }
        let mut row_identity = BTreeMap::new();
        for (&index, (name, painted)) in self.keys.iter().zip(identity) {
            let value = Primitive::from_driver(&actual[index], &self.declarations[index])
                .ok_or_else(|| refusal(UNPROVEN))?;
            if self.headers[index] != *name || !value.matches_painted(painted) {
                return Err(refusal(UNPROVEN));
            }
            row_identity.insert(name.clone(), Some(value.owned()));
        }

        let mut original_values = BTreeMap::new();
        let mut current_values = BTreeMap::new();
        let mut changed_columns = Vec::with_capacity(changes.len());
        for (name, original, replacement) in changes {
            let index = self
                .headers
                .iter()
                .position(|header| header == name)
                .ok_or_else(|| refusal(UNPROVEN))?;
            if self.keys.contains(&index)
                || !self.declarations[index].eq_ignore_ascii_case("TEXT")
                || original_values.contains_key(name)
                || original
                    .iter()
                    .chain(replacement.iter())
                    .any(|text| text.len() > 16 * 1024 || text.contains('\0'))
            {
                return Err(refusal(UNSUPPORTED));
            }
            let proven = match actual[index].as_ref() {
                Some(Value::String(value)) if original.as_deref() == Some(value.as_str()) => {
                    Some(Value::String(value.clone()))
                }
                Some(Value::Null) if original.is_none() => None,
                _ => return Err(refusal(UNPROVEN)),
            };
            if original == replacement {
                return Err(refusal(UNPROVEN));
            }
            original_values.insert(name.clone(), proven);
            current_values.insert(name.clone(), replacement.clone().map(Value::String));
            changed_columns.push(name.clone());
        }
        Ok(PendingRowChange {
            row_identity,
            original_values,
            current_values,
            changed_columns,
            delete_marked: false,
            insert_marked: false,
            expression_values: BTreeMap::new(),
        })
    }
}

#[cfg(test)]
mod tests;
