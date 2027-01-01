//! Normalize and translate dialect-specific column defaults.

use super::PlanOptions;
use super::super::types::PlanRequirement;

fn is_postgres_character_type_cast(cast_type: &str) -> bool {
    let compact = cast_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();

    [
        "bpchar",
        "character",
        "char",
        "charactervarying",
        "varchar",
        "text",
    ]
    .iter()
    .any(|base| {
        if compact == *base {
            return true;
        }
        let Some(typmod) = compact
            .strip_prefix(base)
            .and_then(|suffix| suffix.strip_prefix('('))
            .and_then(|suffix| suffix.strip_suffix(')'))
        else {
            return false;
        };
        !typmod.is_empty() && typmod.chars().all(|ch| ch.is_ascii_digit())
    })
}

/// Returns the quoted SQL-standard string literal only when the expression is
/// exactly a PostgreSQL character-type cast. Backslashes are rejected because
/// PostgreSQL and MySQL can interpret them differently under their SQL modes.
fn postgres_character_literal_cast(default: &str) -> Option<&str> {
    let expression = default.trim();
    let bytes = expression.as_bytes();
    if bytes.first() != Some(&b'\'') {
        return None;
    }

    let mut cursor = 1;
    let mut literal_end = None;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\\' => return None,
            b'\'' if bytes.get(cursor + 1) == Some(&b'\'') => cursor += 2,
            b'\'' => {
                literal_end = Some(cursor + 1);
                break;
            }
            _ => cursor += 1,
        }
    }

    let literal_end = literal_end?;
    let literal = &expression[..literal_end];
    let cast_type = expression[literal_end..].trim().strip_prefix("::")?.trim();
    is_postgres_character_type_cast(cast_type).then_some(literal)
}

/// Strips source-dialect-specific default expressions that would be invalid
/// in the target dialect (e.g. PostgreSQL `nextval()` in MySQL), while
/// preserving simple character defaults after removing a known catalog cast.
pub(super) fn strip_dialect_specific_defaults(
    op: &mut super::super::operations::MigrationOperation,
    warnings: &mut Vec<String>,
    requirements: &mut Vec<PlanRequirement>,
) -> bool {
    use super::super::operations::MigrationOperation;

    let operation_key = op.key();
    let pg_patterns = ["nextval(", "::regclass", "::"];
    let has_dialect_syntax = |default: &str| {
        let lowered = default.to_ascii_lowercase();
        pg_patterns.iter().any(|pattern| lowered.contains(pattern))
    };
    let strip = |col: &mut super::super::types::ColumnSnapshot, table: &str, w: &mut Vec<String>| {
        if let Some(ref d) = col.default_value {
            if let Some(literal) = postgres_character_literal_cast(d) {
                w.push(format!(
                    "Mapped PostgreSQL character default cast for {}.{} to a portable string literal",
                    table, col.name
                ));
                col.default_value = Some(literal.to_string());
            } else if has_dialect_syntax(d) {
                w.push(format!(
                    "Stripped dialect-specific default for {}.{}: {}",
                    table, col.name, d
                ));
                col.default_value = None;
            }
        }
    };
    match op {
        MigrationOperation::AddColumn { table, column } => {
            strip(column, table, warnings);
            true
        }
        MigrationOperation::CreateTable { table, columns, .. } => {
            for c in columns {
                strip(c, table, warnings);
            }
            true
        }
        MigrationOperation::SetDefault {
            table,
            column,
            to: Some(default),
            ..
        } => {
            if let Some(literal) = postgres_character_literal_cast(default) {
                warnings.push(format!(
                    "Mapped PostgreSQL character default cast for {table}.{column} to a portable string literal"
                ));
                *default = literal.to_string();
                true
            } else if has_dialect_syntax(default) {
                warnings.push(format!(
                    "Stripped dialect-specific default for {table}.{column}: {default}"
                ));
                requirements.push(PlanRequirement::Unsupported {
                    operation: operation_key,
                    reason: format!(
                        "Cannot safely translate PostgreSQL default expression for MySQL column `{column}`"
                    ),
                });
                false
            } else {
                true
            }
        }
        _ => true,
    }
}

pub(super) fn resolve_type(
    opts: &PlanOptions<'_>,
    table: &str,
    col_name: &str,
    source_type: &str,
) -> Result<String, String> {
    if let Some(mapper) = opts.type_mapper {
        mapper(table, source_type, col_name)
    } else {
        Ok(source_type.to_string())
    }
}

fn is_mysql_bit_boolean_type(data_type: &str) -> bool {
    let compact = data_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    matches!(compact.as_str(), "bit" | "bit(1)")
}

fn is_mysql_boolean_type(data_type: &str) -> bool {
    let compact = data_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    if is_mysql_bit_boolean_type(data_type) || matches!(compact.as_str(), "bool" | "boolean") {
        return true;
    }

    let Some(suffix) = compact.strip_prefix("tinyint(1)") else {
        return false;
    };
    matches!(
        suffix,
        "" | "unsigned" | "zerofill" | "unsignedzerofill" | "zerofillunsigned"
    )
}

pub(super) fn is_postgres_boolean_type(data_type: &str) -> bool {
    matches!(
        data_type.trim().to_ascii_lowercase().as_str(),
        "bool" | "boolean"
    )
}

fn is_postgres_numeric_type(data_type: &str) -> bool {
    let compact = data_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    if compact.contains('[') {
        return false;
    }
    let base = compact.split('(').next().unwrap_or(compact.as_str());
    matches!(
        base,
        "smallint"
            | "int2"
            | "integer"
            | "int"
            | "int4"
            | "bigint"
            | "int8"
            | "smallserial"
            | "serial2"
            | "serial"
            | "serial4"
            | "bigserial"
            | "serial8"
            | "numeric"
            | "decimal"
            | "real"
            | "float4"
            | "float8"
            | "float"
            | "doubleprecision"
    )
}

fn normalized_mysql_type_base(data_type: &str) -> String {
    data_type
        .trim()
        .to_ascii_lowercase()
        .split('(')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<String>()
}

fn is_mysql_character_type(data_type: &str) -> bool {
    matches!(
        normalized_mysql_type_base(data_type).as_str(),
        "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" | "enum" | "set"
    )
}

fn is_mysql_numeric_default_type(data_type: &str) -> bool {
    matches!(
        normalized_mysql_type_base(data_type).as_str(),
        "tinyint"
            | "smallint"
            | "mediumint"
            | "int"
            | "integer"
            | "bigint"
            | "decimal"
            | "numeric"
            | "float"
            | "double"
            | "real"
            | "year"
    )
}

fn is_postgres_temporal_type(data_type: &str) -> bool {
    let compact = data_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    matches!(
        compact.as_str(),
        "date"
            | "time"
            | "timewithtimezone"
            | "timewithouttimezone"
            | "timetz"
            | "timestamp"
            | "timestampwithtimezone"
            | "timestampwithouttimezone"
            | "timestamptz"
            | "interval"
    ) || compact.starts_with("timestamp(")
        || compact.starts_with("time(")
}

fn is_plain_numeric_literal(value: &str) -> bool {
    let value = value.trim();
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut index = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let mut digits = 0;
    while bytes.get(index).is_some_and(u8::is_ascii_digit) {
        digits += 1;
        index += 1;
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            digits += 1;
            index += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        let exponent_start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if exponent_start == index {
            return false;
        }
    }
    index == bytes.len()
}

fn is_plain_integer_literal(value: &str) -> bool {
    let value = value.trim();
    let digits = value
        .strip_prefix('+')
        .or_else(|| value.strip_prefix('-'))
        .unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn postgres_integer_range(data_type: &str) -> Option<(i128, i128)> {
    let compact = data_type
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    if compact.contains('[') {
        return None;
    }
    match compact.split('(').next().unwrap_or(compact.as_str()) {
        "smallint" | "int2" | "smallserial" | "serial2" => {
            Some((i16::MIN as i128, i16::MAX as i128))
        }
        "integer" | "int" | "int4" | "serial" | "serial4" => {
            Some((i32::MIN as i128, i32::MAX as i128))
        }
        "bigint" | "int8" | "bigserial" | "serial8" => Some((i64::MIN as i128, i64::MAX as i128)),
        _ => None,
    }
}

fn is_compatible_postgres_numeric_literal(target_type: &str, value: &str) -> bool {
    if let Some((min, max)) = postgres_integer_range(target_type) {
        return is_plain_integer_literal(value)
            && value
                .trim()
                .parse::<i128>()
                .map(|number| number >= min && number <= max)
                .unwrap_or(false);
    }

    is_postgres_numeric_type(target_type) && is_plain_numeric_literal(value)
}

fn is_unambiguous_timestamp_expression(value: &str) -> bool {
    let normalized = value.trim().to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        "current_timestamp"
            | "current_timestamp()"
            | "current_date"
            | "current_time"
            | "localtime"
            | "localtimestamp"
            | "now()"
    ) {
        return true;
    }

    ["current_timestamp(", "localtime(", "localtimestamp("]
        .iter()
        .any(|prefix| {
            normalized
                .strip_prefix(prefix)
                .and_then(|precision| precision.strip_suffix(')'))
                .and_then(|precision| precision.parse::<u8>().ok())
                .is_some_and(|precision| precision <= 6)
        })
}

fn is_plain_temporal_literal(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.chars().any(|ch| ch.is_ascii_digit())
        && value
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '-' | '+' | ':' | '.' | ' '))
        && !value.starts_with("0000")
}

/// MySQL exposes character defaults as decoded values (for example `PENDING`),
/// while PostgreSQL requires a string literal (`'PENDING'`). Quote only known
/// MySQL character columns and reject values that could be metadata for an SQL
/// expression; unknown types never get blindly quoted or passed through.
fn apply_mysql_string_default_mapping(
    column: &mut super::super::types::ColumnSnapshot,
    source_type: &str,
    target_type: &str,
    should_translate: bool,
) -> Result<(), String> {
    if !should_translate {
        return Ok(());
    }
    let Some(default) = column.default_value.as_deref() else {
        return Ok(());
    };

    if is_mysql_character_type(source_type) {
        // The boolean mapper has already handled strict 0/1 overrides to a
        // PostgreSQL boolean. Any remaining default on a boolean target has
        // already failed closed there.
        if is_postgres_boolean_type(target_type) {
            return Ok(());
        }
        if !is_postgres_character_type_cast(target_type) {
            return Err(format!(
                "Cannot safely translate MySQL string default `{default}` on column `{}` to PostgreSQL type `{target_type}`",
                column.name
            ));
        }
        let trimmed = default.trim();
        let lowered = trimmed.to_ascii_lowercase();
        let suspicious = trimmed.is_empty()
            || trimmed
                .chars()
                .any(|ch| ch.is_control() || ch == '\\' || matches!(ch, '(' | ')'))
            || matches!(
                lowered.as_str(),
                "current_timestamp"
                    | "current_timestamp()"
                    | "current_date"
                    | "current_time"
                    | "localtime"
                    | "localtimestamp"
                    | "now()"
            );
        if suspicious {
            return Err(format!(
                "Cannot safely translate MySQL default expression `{default}` on string column `{}`",
                column.name
            ));
        }
        column.default_value = Some(format!("'{}'", default.replace('\'', "''")));
        return Ok(());
    }

    if matches!(
        normalized_mysql_type_base(source_type).as_str(),
        "date" | "time" | "datetime" | "timestamp"
    ) {
        if !is_postgres_temporal_type(target_type) {
            return Err(format!(
                "Cannot safely translate MySQL temporal default `{default}` on column `{}` to PostgreSQL type `{target_type}`",
                column.name
            ));
        }
        if is_unambiguous_timestamp_expression(default) {
            return Ok(());
        }
        if is_plain_temporal_literal(default) {
            column.default_value = Some(format!("'{}'", default.replace('\'', "''")));
            return Ok(());
        }
        return Err(format!(
            "Cannot safely translate MySQL temporal default `{default}` on column `{}`",
            column.name
        ));
    }

    if is_mysql_numeric_default_type(source_type) {
        if is_compatible_postgres_numeric_literal(target_type, default)
            || (is_postgres_boolean_type(target_type)
                && matches!(
                    default.trim().to_ascii_lowercase().as_str(),
                    "true" | "false"
                ))
        {
            return Ok(());
        }
        return Err(format!(
            "Cannot safely translate MySQL numeric default expression `{default}` on column `{}`",
            column.name
        ));
    }

    // Explicitly preserve only defaults whose SQL meaning is unambiguous for
    // the mapped PostgreSQL type. Everything else requires human review.
    let safe_for_target = is_compatible_postgres_numeric_literal(target_type, default)
        || (is_postgres_boolean_type(target_type)
            && matches!(
                default.trim().to_ascii_lowercase().as_str(),
                "true" | "false"
            ))
        || (is_postgres_temporal_type(target_type) && is_unambiguous_timestamp_expression(default));
    if safe_for_target {
        Ok(())
    } else {
        Err(format!(
            "Cannot safely translate MySQL default `{default}` on column `{}` with unknown source type `{source_type}`",
            column.name
        ))
    }
}

fn translate_mysql_boolean_default(source_type: &str, default: &str) -> Option<&'static str> {
    if is_mysql_bit_boolean_type(source_type) {
        return match default.trim().to_ascii_lowercase().as_str() {
            "b'1'" | "0b1" => Some("TRUE"),
            "b'0'" | "0b0" => Some("FALSE"),
            _ => None,
        };
    }

    match default.trim().to_ascii_lowercase().as_str() {
        "1" | "true" => Some("TRUE"),
        "0" | "false" => Some("FALSE"),
        _ => None,
    }
}

pub(super) fn mapped_mysql_boolean_default(
    source_type: &str,
    target_type: &str,
    default: &str,
    should_translate: bool,
) -> Result<Option<&'static str>, ()> {
    if !should_translate {
        return Ok(None);
    }

    let source_is_boolean = is_mysql_boolean_type(source_type);
    let source_is_bit_boolean = is_mysql_bit_boolean_type(source_type);
    let target_is_boolean = is_postgres_boolean_type(target_type);
    let target_is_numeric = is_postgres_numeric_type(target_type);

    if target_is_boolean {
        if source_is_bit_boolean || source_is_boolean {
            return translate_mysql_boolean_default(source_type, default)
                .map(Some)
                .ok_or(());
        }

        // An explicit type override can request a PostgreSQL boolean for a
        // non-boolean MySQL type. Only exact numeric boolean literals have a
        // safe, unambiguous mapping; expressions and other values fail closed.
        return match default.trim() {
            "1" => Ok(Some("TRUE")),
            "0" => Ok(Some("FALSE")),
            _ => Err(()),
        };
    }

    if source_is_boolean {
        if !target_is_numeric {
            return Err(());
        }

        if source_is_bit_boolean {
            return match default.trim().to_ascii_lowercase().as_str() {
                "b'1'" | "0b1" => Ok(Some("1")),
                "b'0'" | "0b0" => Ok(Some("0")),
                _ => Err(()),
            };
        }

        return match default.trim().to_ascii_lowercase().as_str() {
            "1" | "0" => Ok(None),
            "true" => Ok(Some("1")),
            "false" => Ok(Some("0")),
            _ => Err(()),
        };
    }

    Ok(None)
}

pub(super) fn apply_mysql_boolean_default_mapping(
    column: &mut super::super::types::ColumnSnapshot,
    source_type: &str,
    target_type: &str,
    should_translate: bool,
) -> Result<(), String> {
    if should_translate {
        if let Some(default) = &column.default_value {
            match mapped_mysql_boolean_default(source_type, target_type, default, should_translate)
            {
                Ok(Some(translated)) => column.default_value = Some(translated.to_string()),
                Ok(None) => {}
                Err(()) => {
                    return Err(format!(
                    "Cannot safely translate MySQL default `{default}` on column `{}` for PostgreSQL type `{target_type}`",
                    column.name,
                ));
                }
            }
        }
    }
    apply_mysql_string_default_mapping(column, source_type, target_type, should_translate)
}
