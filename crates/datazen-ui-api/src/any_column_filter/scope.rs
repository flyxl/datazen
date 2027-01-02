
use crate::cell_types::CellType;
use crate::cell_types::CellType::{Date, DateTime, Enum, Number, Text, Time, Unknown};
#[cfg(test)]
use crate::cell_types::{
    resolve_cell_type,
    CellType::{Bool, Bytes, Json, Uuid},
    CellTypeHints, CellTypeMatch, CellTypeRule,
};
use std::collections::BTreeSet;

pub fn base_searchable_cell_types() -> BTreeSet<CellType> {
    [Text, Enum, Unknown].into_iter().collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueSearchTypeGroup {
    Number,
    Datetime,
}

impl ValueSearchTypeGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Datetime => "datetime",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueSearchTypeScope {
    Text,
    TextNumber,
    TextDatetime,
    TextNumberDatetime,
}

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
