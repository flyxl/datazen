//! Cell families searchable under each any-column scope.

use crate::cell_types::CellType;
use crate::cell_types::CellType::{Date, DateTime, Enum, Number, Text, Time, Unknown};
#[cfg(test)]
use crate::cell_types::{
    resolve_cell_type,
    CellType::{Bool, Bytes, Json, Uuid},
    CellTypeHints, CellTypeMatch, CellTypeRule,
};
use std::collections::BTreeSet;

/// React `BASE_SEARCHABLE_CELL_TYPES`: text/enum/unknown always match.
pub fn base_searchable_cell_types() -> BTreeSet<CellType> {
    [Text, Enum, Unknown].into_iter().collect()
}

/// React `ValueSearchTypeGroup` — the driver-declared extra groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueSearchTypeGroup {
    Number,
    Datetime,
}

impl ValueSearchTypeGroup {
    /// The exact React literal.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Datetime => "datetime",
        }
    }
}

/// React `ValueSearchTypeScope` — the four scopes the dialog offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueSearchTypeScope {
    Text,
    TextNumber,
    TextDatetime,
    TextNumberDatetime,
}

/// React `cellTypesForScope(scope)`: the base set plus the named groups'
/// cell types. `number` adds `number`; `datetime` adds `date`/`time`/
/// `datetime`. The scope string is parsed by substring in React; this
/// enum is the closed twin, so each variant names its exact contents.
pub fn cell_types_for_scope(scope: ValueSearchTypeScope) -> BTreeSet<CellType> {
    let mut types = base_searchable_cell_types();
    if matches!(
        scope,
        ValueSearchTypeScope::TextNumber | ValueSearchTypeScope::TextNumberDatetime
    ) {
        types.insert(Number);
    }
    if matches!(
        scope,
        ValueSearchTypeScope::TextDatetime | ValueSearchTypeScope::TextNumberDatetime
    ) {
        types.extend([Date, Time, DateTime]);
    }
    types
}

#[cfg(test)]
mod tests;
