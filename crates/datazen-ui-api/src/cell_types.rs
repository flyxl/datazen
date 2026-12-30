//! Shared classifier for grid cells and any-column search.
//! Rule order is significant. JSON wins over binary and explicit text over numbers.

/// React `CellType` (the `@datazen/extension-points` union).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CellType {
    Text,
    Number,
    Bool,
    Date,
    Time,
    DateTime,
    Json,
    Bytes,
    Enum,
    Uuid,
    Unknown,
}

impl CellType {
    /// The exact React literal.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Bool => "bool",
            Self::Date => "date",
            Self::Time => "time",
            Self::DateTime => "datetime",
            Self::Json => "json",
            Self::Bytes => "bytes",
            Self::Enum => "enum",
            Self::Uuid => "uuid",
            Self::Unknown => "unknown",
        }
    }
}

/// React `CellTypeMatch` — how a rule's pattern compares to a type name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellTypeMatch {
    Exact,
    Prefix,
    Suffix,
    Substring,
    Token,
    TokenPrefix,
}

/// React `CellTypeRule`. The pattern is a `&'static str` because the shared
/// table and driver hint tables are static metadata; dynamic patterns are
/// not needed by any caller of the filter expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellTypeRule {
    pub match_kind: CellTypeMatch,
    pub pattern: &'static str,
    pub cell_type: CellType,
}

/// React `CellTypeHints` — the driver's dialect-specific declarations.
/// Every field defaults to "not declared" (an empty list).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellTypeHints {
    /// Evaluated before the shared table; the first hit wins.
    pub overrides: Vec<CellTypeRule>,
    /// Type names the driver reports as enumerations.
    pub enum_types: Vec<String>,
    /// Type names whose values carry a zone.
    pub zoned_types: Vec<String>,
    /// Type names that cannot be edited in place.
    pub read_only_types: Vec<String>,
}

const fn rule(
    match_kind: CellTypeMatch,
    pattern: &'static str,
    cell_type: CellType,
) -> CellTypeRule {
    CellTypeRule {
        match_kind,
        pattern,
        cell_type,
    }
}

use CellType::{Bool, Bytes, Date, DateTime, Enum, Json, Number, Text, Time, Unknown, Uuid};
use CellTypeMatch::{Exact, Prefix, Substring, Suffix, Token, TokenPrefix};

/// React `DEFAULT_CELL_TYPE_RULES`, in evaluation order. The order is
/// load-bearing: `json` precedes the binary rules, and the explicit text
/// block (`point` contains `int`) precedes the numeric rules.
pub const DEFAULT_CELL_TYPE_RULES: &[CellTypeRule] = &[
    // Low-cardinality enumerations.
    rule(TokenPrefix, "enum", Enum),
    rule(TokenPrefix, "set", Enum),
    // Structured values.
    rule(Substring, "json", Json),
    rule(Token, "array", Json),
    rule(Suffix, "[]", Json),
    // Binary.
    rule(TokenPrefix, "fixedstring", Bytes),
    rule(Substring, "bytea", Bytes),
    rule(Substring, "blob", Bytes),
    rule(Substring, "binary", Bytes),
    rule(Exact, "raw", Bytes),
    rule(Exact, "image", Bytes),
    // UUID.
    rule(TokenPrefix, "uuid", Uuid),
    rule(Exact, "uniqueidentifier", Uuid),
    // Booleans.
    rule(Substring, "bool", Bool),
    // Date and time: timestamp/datetime first.
    rule(Substring, "timestamp", DateTime),
    rule(Substring, "datetime", DateTime),
    // PostgreSQL's `interval` is text on the wire.
    rule(Token, "interval", Text),
    rule(Exact, "date", Date),
    rule(TokenPrefix, "date", Date),
    rule(Exact, "time", Time),
    rule(TokenPrefix, "time", Time),
    // Explicit text block, before the numeric rules (`point` contains `int`).
    rule(Token, "bit", Text),
    rule(Token, "varbit", Text),
    rule(Token, "xml", Text),
    rule(Token, "inet", Text),
    rule(Token, "cidr", Text),
    rule(Token, "macaddr", Text),
    rule(Token, "macaddr8", Text),
    rule(Token, "geometry", Text),
    rule(Token, "geography", Text),
    rule(Token, "point", Text),
    rule(Token, "polygon", Text),
    rule(Token, "linestring", Text),
    rule(Token, "hstore", Text),
    rule(Token, "year", Text),
    // `money` is money-formatted text; parsing it would corrupt the value.
    rule(Token, "money", Text),
    // Numbers: whole tokens only; unsigned integers get their own prefix.
    rule(TokenPrefix, "int", Number),
    rule(TokenPrefix, "uint", Number),
    rule(Token, "bigint", Number),
    rule(Token, "smallint", Number),
    rule(Token, "tinyint", Number),
    rule(Token, "mediumint", Number),
    rule(Substring, "serial", Number),
    rule(TokenPrefix, "numeric", Number),
    rule(TokenPrefix, "decimal", Number),
    rule(TokenPrefix, "dec", Number),
    rule(TokenPrefix, "float", Number),
    rule(TokenPrefix, "double", Number),
    rule(TokenPrefix, "real", Number),
    rule(TokenPrefix, "number", Number),
    // Character family.
    rule(TokenPrefix, "varchar", Text),
    rule(TokenPrefix, "nvarchar", Text),
    rule(TokenPrefix, "nchar", Text),
    rule(TokenPrefix, "char", Text),
    rule(Token, "bpchar", Text),
    rule(Token, "character", Text),
    rule(Token, "varying", Text),
    rule(TokenPrefix, "text", Text),
    rule(Token, "tinytext", Text),
    rule(Token, "mediumtext", Text),
    rule(Token, "longtext", Text),
    rule(Token, "clob", Text),
    rule(Token, "string", Text),
    rule(Token, "citext", Text),
    rule(Token, "name", Text),
];

/// Lower-case, trimmed type name (React `normalizeTypeName`).
pub fn normalize_type_name(data_type: Option<&str>) -> String {
    data_type.unwrap_or("").trim().to_lowercase()
}

/// A token is a run of letters, digits and underscores; everything else is a
/// separator. `int(11) unsigned` → `["int", "11", "unsigned"]`.
pub fn tokenize_type_name(type_name: &str) -> Vec<String> {
    normalize_type_name(Some(type_name))
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether one rule matches a type name (React `matchCellTypeRule`).
pub fn match_cell_type_rule(type_name: &str, rule: &CellTypeRule) -> bool {
    let normalized = normalize_type_name(Some(type_name));
    let pattern = rule.pattern.to_lowercase();
    match rule.match_kind {
        Exact => normalized == pattern,
        Prefix => normalized.starts_with(&pattern),
        Suffix => normalized.ends_with(&pattern),
        Substring => normalized.contains(&pattern),
        Token => tokenize_type_name(&normalized)
            .iter()
            .any(|token| token == &pattern),
        TokenPrefix => tokenize_type_name(&normalized)
            .iter()
            .any(|token| token.starts_with(&pattern)),
    }
}

/// Driver hint names match on tokens, but may also name a whole type
/// (`user-defined`), which is not a token of it (React `matchesHintName`).
pub fn matches_hint_name(type_name: &str, name: &str) -> bool {
    let pattern = name.trim().to_lowercase();
    if pattern.is_empty() {
        return false;
    }
    if tokenize_type_name(type_name)
        .iter()
        .any(|token| token == &pattern || token.starts_with(&pattern))
    {
        return true;
    }
    normalize_type_name(Some(type_name)).contains(&pattern)
}

/// React `resolveCellType`: overrides → enum types → shared table → unknown.
pub fn resolve_cell_type(data_type: Option<&str>, hints: Option<&CellTypeHints>) -> CellType {
    let type_name = normalize_type_name(data_type);
    if type_name.is_empty() {
        return Unknown;
    }
    if let Some(hints) = hints {
        for rule in &hints.overrides {
            if match_cell_type_rule(&type_name, rule) {
                return rule.cell_type;
            }
        }
        for name in &hints.enum_types {
            if matches_hint_name(&type_name, name) {
                return Enum;
            }
        }
    }
    for rule in DEFAULT_CELL_TYPE_RULES {
        if match_cell_type_rule(&type_name, rule) {
            return rule.cell_type;
        }
    }
    Unknown
}
