//! Validation of an explicit native type in the Data Transfer CREATE renderer.
use sqlparser::{
    ast::{ArrayElemTypeDef, DataType},
    dialect::GenericDialect,
    parser::Parser,
    tokenizer::Token,
};

/// Parse exactly one built-in SQL data type. Only the canonical type can be
/// given to the CREATE renderer. A column clause, identifier, comment, string
/// literal, or additional statement cannot occupy a type field.
pub fn canonical_transfer_column_type(raw: &str) -> Result<String, &'static str> {
    const INVALID: &str = "Enter a built-in target data type such as INTEGER or VARCHAR(255).";
    let raw = raw.trim();
    if raw.is_empty()
        || raw.len() > 160
        || !raw.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'_' | b' ' | b'(' | b')' | b',' | b'[' | b']')
        })
    {
        return Err(INVALID);
    }
    let mut parser = Parser::new(&GenericDialect)
        .try_with_sql(raw)
        .map_err(|_| INVALID)?;
    let data_type = parser.parse_data_type().map_err(|_| INVALID)?;
    if parser.peek_token().token != Token::EOF || !builtin(&data_type) {
        return Err(INVALID);
    }
    Ok(data_type.to_string())
}

fn builtin(data_type: &DataType) -> bool {
    match data_type {
        DataType::Custom(..) => false,
        DataType::Array(
            ArrayElemTypeDef::AngleBracket(inner)
            | ArrayElemTypeDef::SquareBracket(inner, _)
            | ArrayElemTypeDef::Parenthesis(inner),
        ) => builtin(inner),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::canonical_transfer_column_type;

    #[test]
    fn one_builtin_type_has_no_sql_statement_or_column_clauses() {
        assert_eq!(
            canonical_transfer_column_type("varchar(42)"),
            Ok("VARCHAR(42)".into())
        );
        for invalid in [
            "TEXT NOT NULL",
            "TEXT DEFAULT 5",
            "TEXT, another INT",
            "TEXT -- hi",
            "TEXT); DROP TABLE t;",
            "money();",
            "SELECT",
            "text;",
        ] {
            assert!(
                canonical_transfer_column_type(invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
