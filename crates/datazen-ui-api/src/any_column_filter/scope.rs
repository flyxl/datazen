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
mod tests {
    use super::*;
    use CellTypeMatch::Token;

    #[test]
    fn scope_sets_are_the_exact_react_sets() {
        let base = base_searchable_cell_types();
        assert_eq!(base, [Text, Enum, Unknown].into_iter().collect());
        assert_eq!(cell_types_for_scope(ValueSearchTypeScope::Text), base);
        let number = cell_types_for_scope(ValueSearchTypeScope::TextNumber);
        assert_eq!(number, [Text, Enum, Unknown, Number].into_iter().collect());
        let datetime = cell_types_for_scope(ValueSearchTypeScope::TextDatetime);
        assert_eq!(
            datetime,
            [Text, Enum, Unknown, Date, Time, DateTime]
                .into_iter()
                .collect()
        );
        let both = cell_types_for_scope(ValueSearchTypeScope::TextNumberDatetime);
        assert_eq!(
            both,
            [Text, Enum, Unknown, Number, Date, Time, DateTime]
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn group_spellings_are_the_react_literals() {
        assert_eq!(ValueSearchTypeGroup::Number.as_str(), "number");
        assert_eq!(ValueSearchTypeGroup::Datetime.as_str(), "datetime");
    }

    #[test]
    fn base_types_resolve_to_the_always_searchable_family() {
        assert_eq!(resolve_cell_type(Some("VARCHAR(32)"), None), Text);
        assert_eq!(resolve_cell_type(Some("text"), None), Text);
        assert_eq!(resolve_cell_type(Some("enum('a','b')"), None), Enum);
        assert_eq!(resolve_cell_type(Some("USER-DEFINED"), None), Unknown);
        // A name with no matching rule is unknown (still text-searchable).
        assert_eq!(resolve_cell_type(Some("mystery_type"), None), Unknown);
        assert_eq!(resolve_cell_type(None, None), Unknown);
        assert_eq!(resolve_cell_type(Some("  "), None), Unknown);
    }

    #[test]
    fn the_explicit_text_block_beats_the_numeric_rules() {
        // `point` contains `int`; `money` looks numeric but is text.
        for name in [
            "point", "polygon", "money", "inet", "geometry", "year", "bit",
        ] {
            assert_eq!(resolve_cell_type(Some(name), None), Text, "{name}");
        }
        // A trailing `[]` makes an array JSON, not text.
        assert_eq!(resolve_cell_type(Some("text[]"), None), Json);
    }

    #[test]
    fn numeric_and_temporal_types_resolve_to_group_gated_families() {
        assert_eq!(resolve_cell_type(Some("int(11) unsigned"), None), Number);
        assert_eq!(resolve_cell_type(Some("uint64"), None), Number);
        assert_eq!(resolve_cell_type(Some("numeric(10,2)"), None), Number);
        assert_eq!(resolve_cell_type(Some("timestamp"), None), DateTime);
        assert_eq!(resolve_cell_type(Some("timestamptz"), None), DateTime);
        assert_eq!(resolve_cell_type(Some("date"), None), Date);
        assert_eq!(resolve_cell_type(Some("time"), None), Time);
        // timestamp/datetime come first, so the date/time rules do not steal.
        assert_eq!(resolve_cell_type(Some("datetime"), None), DateTime);
    }

    #[test]
    fn skipped_families_resolve_to_their_non_searchable_types() {
        assert_eq!(resolve_cell_type(Some("boolean"), None), Bool);
        assert_eq!(resolve_cell_type(Some("jsonb"), None), Json);
        assert_eq!(resolve_cell_type(Some("bytea"), None), Bytes);
        assert_eq!(resolve_cell_type(Some("blob"), None), Bytes);
        assert_eq!(resolve_cell_type(Some("uuid"), None), Uuid);
        assert_eq!(resolve_cell_type(Some("uniqueidentifier"), None), Uuid);
    }

    #[test]
    fn driver_overrides_win_then_enum_types_then_the_shared_table() {
        let hints = CellTypeHints {
            overrides: vec![CellTypeRule {
                match_kind: Token,
                pattern: "timestamp",
                cell_type: Bytes,
            }],
            enum_types: vec![String::from("user-defined")],
            ..CellTypeHints::default()
        };
        // SQL Server's `timestamp` is a rowversion, not a time.
        assert_eq!(resolve_cell_type(Some("timestamp"), Some(&hints)), Bytes);
        // A whole-name hint names an enum even though it is not a token.
        assert_eq!(resolve_cell_type(Some("USER-DEFINED"), Some(&hints)), Enum);
        // Without hints the same names take their shared-table answers.
        assert_eq!(resolve_cell_type(Some("timestamp"), None), DateTime);
        assert_eq!(resolve_cell_type(Some("USER-DEFINED"), None), Unknown);
    }

    #[test]
    fn as_str_pins_every_cell_type_literal() {
        for (cell_type, literal) in [
            (Text, "text"),
            (Number, "number"),
            (Bool, "bool"),
            (Date, "date"),
            (Time, "time"),
            (DateTime, "datetime"),
            (Json, "json"),
            (Bytes, "bytes"),
            (Enum, "enum"),
            (Uuid, "uuid"),
            (Unknown, "unknown"),
        ] {
            assert_eq!(cell_type.as_str(), literal);
        }
    }
}
