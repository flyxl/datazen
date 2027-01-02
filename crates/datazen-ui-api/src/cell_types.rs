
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellTypeMatch {
    Exact,
    Prefix,
    Suffix,
    Substring,
    Token,
    TokenPrefix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellTypeRule {
    pub match_kind: CellTypeMatch,
    pub pattern: &'static str,
    pub cell_type: CellType,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellTypeHints {
    pub overrides: Vec<CellTypeRule>,
    pub enum_types: Vec<String>,
    pub zoned_types: Vec<String>,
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

pub const DEFAULT_CELL_TYPE_RULES: &[CellTypeRule] = &[
    rule(TokenPrefix, "enum", Enum),
    rule(TokenPrefix, "set", Enum),
    rule(Substring, "json", Json),
    rule(Token, "array", Json),
    rule(Suffix, "[]", Json),
    rule(TokenPrefix, "fixedstring", Bytes),
    rule(Substring, "bytea", Bytes),
    rule(Substring, "blob", Bytes),
    rule(Substring, "binary", Bytes),
    rule(Exact, "raw", Bytes),
    rule(Exact, "image", Bytes),
    rule(TokenPrefix, "uuid", Uuid),
    rule(Exact, "uniqueidentifier", Uuid),
    rule(Substring, "bool", Bool),
    rule(Substring, "timestamp", DateTime),
    rule(Substring, "datetime", DateTime),
    rule(Token, "interval", Text),
    rule(Exact, "date", Date),
    rule(TokenPrefix, "date", Date),
    rule(Exact, "time", Time),
    rule(TokenPrefix, "time", Time),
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
    rule(Token, "money", Text),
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

pub fn normalize_type_name(data_type: Option<&str>) -> String {
    data_type.unwrap_or("").trim().to_lowercase()
}

pub fn tokenize_type_name(type_name: &str) -> Vec<String> {
    normalize_type_name(Some(type_name))
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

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
