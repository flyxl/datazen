
const IRREGULAR_SINGULARS: &[(&str, &str)] = &[
    ("people", "person"),
    ("children", "child"),
    ("men", "man"),
    ("women", "woman"),
    ("teeth", "tooth"),
    ("feet", "foot"),
    ("geese", "goose"),
    ("mice", "mouse"),
    ("oxen", "ox"),
    ("indices", "index"),
    ("matrices", "matrix"),
    ("vertices", "vertex"),
    ("criteria", "criterion"),
    ("phenomena", "phenomenon"),
    ("data", "data"),
];

const SINGULAR_LOOKING: &[&str] = &[
    "address",
    "status",
    "business",
    "access",
    "class",
    "process",
    "analysis",
    "series",
    "species",
    "news",
    "boss",
    "alias",
    "alias_",
    "gas",
    "lens",
    "atlas",
    "campus",
    "corpus",
    "census",
    "plus",
    "bonus",
    "virus",
    "cactus",
    "focus",
    "radius",
    "surplus",
    "apparatus",
    "status_",
];

pub fn split_identifier_words(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let boundary = match prev {
            Some(p) => {
                (p.is_ascii_lowercase() || p.is_ascii_digit()) && c.is_ascii_uppercase()
                    || p.is_ascii_uppercase()
                        && c.is_ascii_uppercase()
                        && chars.get(i + 1).is_some_and(|&n| n.is_ascii_lowercase())
            }
            None => false,
        };
        if boundary && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(c.to_ascii_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

pub fn normalize_identifier(value: &str) -> String {
    split_identifier_words(value).join("_")
}

pub fn singularize(table_name: &str) -> String {
    let mut words = split_identifier_words(table_name);
    let Some(last) = words.last_mut() else {
        return table_name.to_string();
    };
    if let Some(irregular) = irregular_singular(last) {
        *last = irregular.to_string();
        return words.join("_");
    }
    if is_singular_looking(last) {
        return words.join("_");
    }
    if last.ends_with("ies") && last.len() > 4 {
        *last = format!("{}y", &last[..last.len() - 3]);
        return words.join("_");
    }
    if last.ends_with("ses")
        || last.ends_with("xes")
        || last.ends_with("zes")
        || last.ends_with("ches")
        || last.ends_with("shes")
    {
        *last = last[..last.len() - 2].to_string();
        return words.join("_");
    }
    if last.ends_with('s') && !last.ends_with("ss") && last.len() > 3 {
        *last = last[..last.len() - 1].to_string();
        return words.join("_");
    }
    words.join("_")
}

fn irregular_singular(word: &str) -> Option<&'static str> {
    IRREGULAR_SINGULARS
        .iter()
        .find(|(plural, _)| *plural == word)
        .map(|(_, singular)| *singular)
}

fn is_singular_looking(word: &str) -> bool {
    SINGULAR_LOOKING.iter().any(|entry| *entry == word)
}

pub fn is_generic_key_name(key_column: &str) -> bool {
    let normalized = normalize_identifier(key_column);
    matches!(normalized.as_str(), "id" | "uuid" | "pk")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeFamily {
    Numeric,
    String,
    Uuid,
    Temporal,
    Boolean,
    Binary,
    Json,
    Other,
}

const UUID_TYPE_SPELLINGS: &[&str] = &["uuid", "guid"];

const NUMERIC_TYPE_SPELLINGS: &[&str] = &[
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "bigint",
    "smallint",
    "tinyint",
    "mediumint",
    "serial",
    "bigserial",
    "smallserial",
    "number",
    "numeric",
    "decimal",
    "dec",
    "real",
    "double",
    "double precision",
    "float",
    "float4",
    "float8",
    "money",
    "unsigned big int",
];

const BOOLEAN_TYPE_SPELLINGS: &[&str] = &["bool", "boolean", "bit"];

const TEMPORAL_TYPE_SPELLINGS: &[&str] = &[
    "date",
    "time",
    "timetz",
    "timestamp",
    "timestamptz",
    "datetime",
    "datetime2",
    "smalldatetime",
    "interval",
    "year",
];

const JSON_TYPE_SPELLINGS: &[&str] = &["json", "jsonb"];

const BINARY_TYPE_SPELLINGS: &[&str] = &["bytea", "blob", "binary", "varbinary", "image", "raw"];

const STRING_TYPE_SPELLINGS: &[&str] = &[
    "char",
    "character",
    "nchar",
    "varchar",
    "nvarchar",
    "varchar2",
    "nvarchar2",
    "text",
    "ntext",
    "tinytext",
    "mediumtext",
    "longtext",
    "clob",
    "nclob",
    "citext",
    "string",
    "enum",
    "set",
];

pub fn type_family(data_type: &str) -> TypeFamily {
    let lowered = trim_js_whitespace(data_type).to_lowercase();
    let stripped = strip_trailing_parenthesized(&lowered);
    let collapsed = collapse_js_whitespace(&stripped);
    let trimmed = trim_js_whitespace(&collapsed);
    let unsigned = strip_unsigned_markers(trimmed);
    family_of(unsigned)
}

pub fn normalize_data_type(data_type: &str) -> String {
    let lowered = trim_js_whitespace(data_type).to_lowercase();
    let stripped = strip_trailing_parenthesized(&lowered);
    let collapsed = collapse_js_whitespace(&stripped);
    let unsigned = strip_unsigned_markers(&collapsed);
    trim_js_whitespace(unsigned).to_string()
}

fn family_of(value: &str) -> TypeFamily {
    if UUID_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Uuid;
    }
    if NUMERIC_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Numeric;
    }
    if BOOLEAN_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Boolean;
    }
    if TEMPORAL_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Temporal;
    }
    if JSON_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Json;
    }
    if BINARY_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::Binary;
    }
    if STRING_TYPE_SPELLINGS
        .iter()
        .any(|spelling| *spelling == value)
    {
        return TypeFamily::String;
    }
    TypeFamily::Other
}

fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn is_js_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn trim_js_whitespace(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

fn collapse_js_whitespace(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_run = false;
    for c in value.chars() {
        if is_js_whitespace(c) {
            if !in_run {
                out.push(' ');
                in_run = true;
            }
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

fn strip_trailing_parenthesized(value: &str) -> String {
    if !value.ends_with(')') {
        return value.to_string();
    }
    let tail_start = value.len() - 1;
    for (index, c) in value.char_indices() {
        if c != '(' {
            continue;
        }
        if value[index + 1..tail_start]
            .chars()
            .any(is_js_line_terminator)
        {
            continue;
        }
        return value[..index].to_string();
    }
    value.to_string()
}

fn strip_unsigned_markers(value: &str) -> &str {
    let once = value.strip_prefix("unsigned ").unwrap_or(value);
    once.strip_suffix(" unsigned").unwrap_or(once)
}

#[cfg(test)]
mod tests;
