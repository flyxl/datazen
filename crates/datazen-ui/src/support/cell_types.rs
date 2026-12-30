//! Grid-specific projections of the shared column classifier.

use datazen_ui_api::cell_types::matches_hint_name;
pub use datazen_ui_api::cell_types::{
    match_cell_type_rule, normalize_type_name, resolve_cell_type, tokenize_type_name, CellType,
    CellTypeHints, CellTypeMatch, CellTypeRule, DEFAULT_CELL_TYPE_RULES,
};
use CellType::{Bool, Bytes, Date, DateTime, Enum, Json, Number, Text, Time, Unknown, Uuid};

/// The render family of a value. `Null` belongs to the value, not the type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataTypeFamily {
    Null,
    Bool,
    Number,
    Datetime,
    Json,
    Binary,
    Text,
}

impl DataTypeFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool => "bool",
            Self::Number => "number",
            Self::Datetime => "datetime",
            Self::Json => "json",
            Self::Binary => "binary",
            Self::Text => "text",
        }
    }
}

/// Type names that carry a zone: standard SQL plus the de-facto spellings.
const DEFAULT_ZONED_TYPE_NAMES: &[&str] = &[
    "timestamp with time zone",
    "datetime with time zone",
    "timestamptz",
    "timetz",
    "datetimeoffset",
];

/// Type names that denote an integer column (no fraction).
const INTEGER_TYPE_TOKENS: &[&str] = &[
    "int",
    "int2",
    "int4",
    "int8",
    "int16",
    "int32",
    "int64",
    "int128",
    "int256",
    "integer",
    "uint",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "uint128",
    "uint256",
    "bigint",
    "smallint",
    "tinyint",
    "mediumint",
    "serial",
    "serial2",
    "serial4",
    "serial8",
    "bigserial",
    "smallserial",
];

/// The render family of a cell type. `null` is a property of the value, not
/// of the type, so it is unreachable here.
pub fn cell_type_to_data_type_family(cell_type: CellType) -> DataTypeFamily {
    match cell_type {
        Number => DataTypeFamily::Number,
        Bool => DataTypeFamily::Bool,
        Date | Time | DateTime => DataTypeFamily::Datetime,
        Json => DataTypeFamily::Json,
        Bytes => DataTypeFamily::Binary,
        Text | Enum | Uuid | Unknown => DataTypeFamily::Text,
    }
}

/// Whether the column's values carry a zone, using only the built-in names.
/// Zoned values are edited as plain text: a date picker cannot carry an
/// offset.
///
/// Callers that have the driver's [`CellTypeHints`] must use
/// [`is_zoned_cell_type_with_hints`]: this entry point cannot see
/// `hints.zoned_types`. It remains for the audit's name-only checks and for
/// sites that genuinely have no hints.
pub fn is_zoned_cell_type(data_type: &str) -> bool {
    let type_name = normalize_type_name(Some(data_type));
    if type_name.is_empty() {
        return false;
    }
    DEFAULT_ZONED_TYPE_NAMES
        .iter()
        .any(|name| type_name.contains(name))
}

/// Canonical zoned check: built-in names plus the driver's `zoned_types`.
/// Prefer this over [`is_zoned_cell_type`] whenever hints are available.
pub fn is_zoned_cell_type_with_hints(data_type: &str, hints: Option<&CellTypeHints>) -> bool {
    if is_zoned_cell_type(data_type) {
        return true;
    }
    let type_name = normalize_type_name(Some(data_type));
    hints
        .map(|hints| {
            hints
                .zoned_types
                .iter()
                .any(|name| matches_hint_name(&type_name, name))
        })
        .unwrap_or(false)
}

/// Whether the driver declared this column type as not writable in place.
/// Only the driver can answer this, so there is no shared default.
pub fn is_read_only_cell_type(data_type: Option<&str>, hints: Option<&CellTypeHints>) -> bool {
    let type_name = normalize_type_name(data_type);
    if type_name.is_empty() {
        return false;
    }
    hints
        .map(|hints| {
            hints
                .read_only_types
                .iter()
                .any(|name| matches_hint_name(&type_name, name))
        })
        .unwrap_or(false)
}

/// Whether the column holds whole numbers. The answer comes from the type
/// name because `CellType` folds integers and decimals into one `Number`.
pub fn is_integer_cell_type(data_type: Option<&str>, hints: Option<&CellTypeHints>) -> bool {
    let type_name = normalize_type_name(data_type);
    if type_name.is_empty() {
        return false;
    }
    if resolve_cell_type(Some(&type_name), hints) != Number {
        return false;
    }
    tokenize_type_name(&type_name)
        .iter()
        .any(|token| INTEGER_TYPE_TOKENS.contains(&token.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use CellTypeMatch::Exact;

    #[test]
    fn unicode_override_matches_the_column_type_in_the_grid() {
        let hints = CellTypeHints {
            overrides: vec![CellTypeRule {
                match_kind: Exact,
                pattern: "ÉTAT",
                cell_type: Number,
            }],
            ..CellTypeHints::default()
        };
        let column = Some(" état ");
        assert_eq!(resolve_cell_type(column, Some(&hints)), Number);
        assert!(match_cell_type_rule("état", &hints.overrides[0]));
    }

    #[test]
    fn empty_and_missing_types_are_unknown() {
        assert_eq!(resolve_cell_type(None, None), Unknown);
        assert_eq!(resolve_cell_type(Some("   "), None), Unknown);
    }

    #[test]
    fn resolves_the_common_sql_families() {
        assert_eq!(resolve_cell_type(Some("text"), None), Text);
        assert_eq!(resolve_cell_type(Some("varchar(255)"), None), Text);
        assert_eq!(resolve_cell_type(Some("int(11) unsigned"), None), Number);
        assert_eq!(resolve_cell_type(Some("bigint"), None), Number);
        assert_eq!(resolve_cell_type(Some("numeric(10,2)"), None), Number);
        assert_eq!(resolve_cell_type(Some("bool"), None), Bool);
        assert_eq!(resolve_cell_type(Some("boolean"), None), Bool);
        assert_eq!(resolve_cell_type(Some("date"), None), Date);
        assert_eq!(resolve_cell_type(Some("time"), None), Time);
        assert_eq!(resolve_cell_type(Some("timestamp"), None), DateTime);
        assert_eq!(resolve_cell_type(Some("datetime"), None), DateTime);
        assert_eq!(resolve_cell_type(Some("jsonb"), None), Json);
        assert_eq!(resolve_cell_type(Some("bytea"), None), Bytes);
        assert_eq!(resolve_cell_type(Some("enum('a','b')"), None), Enum);
        assert_eq!(resolve_cell_type(Some("uuid"), None), Uuid);
    }

    #[test]
    fn geometry_and_network_types_stay_text() {
        for name in [
            "point",
            "polygon",
            "geometry",
            "geography",
            "inet",
            "cidr",
            "macaddr",
            "hstore",
            "money",
            "interval",
        ] {
            assert_eq!(resolve_cell_type(Some(name), None), Text, "{name}");
        }
    }

    #[test]
    fn json_precedes_binary_rules() {
        // A composite name like `binary json` must not be stolen by `binary`.
        assert_eq!(resolve_cell_type(Some("binary json"), None), Json);
        assert_eq!(resolve_cell_type(Some("text[]"), None), Json);
        assert_eq!(resolve_cell_type(Some("integer array"), None), Json);
    }

    #[test]
    fn driver_overrides_win_over_the_shared_table() {
        let hints = CellTypeHints {
            overrides: vec![CellTypeRule {
                match_kind: Exact,
                pattern: "timestamp",
                cell_type: Bytes,
            }],
            ..Default::default()
        };
        assert_eq!(resolve_cell_type(Some("timestamp"), Some(&hints)), Bytes);
    }

    #[test]
    fn driver_enum_hints_answer_enum_even_for_opaque_names() {
        let hints = CellTypeHints {
            enum_types: vec!["user-defined".to_owned()],
            ..Default::default()
        };
        assert_eq!(resolve_cell_type(Some("USER-DEFINED"), Some(&hints)), Enum);
    }

    #[test]
    fn tokenize_splits_on_non_identifier_characters() {
        assert_eq!(
            tokenize_type_name("Nullable(Int32)"),
            vec!["nullable", "int32"]
        );
        assert_eq!(
            tokenize_type_name("int(11) unsigned"),
            vec!["int", "11", "unsigned"]
        );
        assert_eq!(tokenize_type_name(""), Vec::<String>::new());
    }

    #[test]
    fn unsigned_integers_are_numbers() {
        for name in ["uint8", "uint64", "uint256"] {
            assert_eq!(resolve_cell_type(Some(name), None), Number, "{name}");
        }
    }

    #[test]
    fn zoned_types_are_detected() {
        assert!(is_zoned_cell_type("timestamptz"));
        assert!(is_zoned_cell_type("timestamp with time zone"));
        assert!(is_zoned_cell_type("datetimeoffset"));
        assert!(!is_zoned_cell_type("timestamp"));
        assert!(!is_zoned_cell_type(""));
        let hints = CellTypeHints {
            zoned_types: vec!["my-zoned".to_owned()],
            ..Default::default()
        };
        assert!(is_zoned_cell_type_with_hints("my-zoned", Some(&hints)));
    }

    #[test]
    fn read_only_types_only_come_from_hints() {
        assert!(!is_read_only_cell_type(Some("rowversion"), None));
        let hints = CellTypeHints {
            read_only_types: vec!["rowversion".to_owned()],
            ..Default::default()
        };
        assert!(is_read_only_cell_type(Some("rowversion"), Some(&hints)));
    }

    #[test]
    fn integers_are_distinguished_from_decimals() {
        assert!(is_integer_cell_type(Some("int8"), None));
        assert!(is_integer_cell_type(Some("serial"), None));
        assert!(is_integer_cell_type(Some("uint64"), None));
        assert!(!is_integer_cell_type(Some("numeric(10,2)"), None));
        assert!(!is_integer_cell_type(Some("text"), None));
        assert!(!is_integer_cell_type(None, None));
    }

    #[test]
    fn families_project_every_cell_type() {
        assert_eq!(cell_type_to_data_type_family(Text), DataTypeFamily::Text);
        assert_eq!(
            cell_type_to_data_type_family(Number),
            DataTypeFamily::Number
        );
        assert_eq!(cell_type_to_data_type_family(Bool), DataTypeFamily::Bool);
        assert_eq!(
            cell_type_to_data_type_family(DateTime),
            DataTypeFamily::Datetime
        );
        assert_eq!(
            cell_type_to_data_type_family(Date),
            DataTypeFamily::Datetime
        );
        assert_eq!(cell_type_to_data_type_family(Json), DataTypeFamily::Json);
        assert_eq!(cell_type_to_data_type_family(Bytes), DataTypeFamily::Binary);
        assert_eq!(cell_type_to_data_type_family(Enum), DataTypeFamily::Text);
        assert_eq!(cell_type_to_data_type_family(Uuid), DataTypeFamily::Text);
        assert_eq!(cell_type_to_data_type_family(Unknown), DataTypeFamily::Text);
    }
}
