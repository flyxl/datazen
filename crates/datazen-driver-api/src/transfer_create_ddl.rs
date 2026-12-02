//! Validate a CREATE TABLE edit before it can replace the generated transfer DDL.
use std::collections::HashSet;

use sqlparser::{
    ast::{
        BinaryOperator, ColumnOption, CommentDef, CreateTable, CreateTableOptions, Expr, SqlOption,
        Statement, TableConstraint, UnaryOperator, Value,
    },
    dialect::{Dialect, dialect_from_str},
    parser::Parser,
    tokenizer::Token,
};

use crate::transfer_column_type::canonical_transfer_column_type;

const INVALID: &str = "Enter one CREATE TABLE statement for the selected target. Keep the reviewed table name and options.";

pub fn reviewed_transfer_create_ddl(
    engine: &str,
    expected_relation: &str,
    generated: &str,
    edit: &str,
) -> Result<String, &'static str> {
    let dialect = dialect_from_str(engine).ok_or(INVALID)?;
    let generated = parse(dialect.as_ref(), generated)?;
    let mut edited = parse(dialect.as_ref(), edit)?;
    scope_name(dialect.as_ref(), expected_relation, &mut edited)?;
    validate_columns(&mut edited, Some(&generated))?;
    let sql = canonical_sql(dialect.as_ref(), &edited)?;
    if header(edited) != header(generated) {
        return Err(INVALID);
    }
    Ok(sql)
}

/// Normalize a profile edit before storing it in the shared React and Rune
/// profile format. Execution still verifies it against the generated plan.
pub fn profile_transfer_create_ddl(
    engine: &str,
    expected_relation: &str,
    edit: &str,
) -> Result<String, &'static str> {
    let dialect = dialect_from_str(engine).ok_or(INVALID)?;
    let mut edited = parse(dialect.as_ref(), edit)?;
    scope_name(dialect.as_ref(), expected_relation, &mut edited)?;
    validate_columns(&mut edited, None)?;
    let canonical = canonical_sql(dialect.as_ref(), &edited)?;
    let options = std::mem::take(&mut edited.table_options);
    let safe_options = match options {
        CreateTableOptions::None => true,
        CreateTableOptions::Plain(options) if engine == "mysql" => {
            options.iter().all(safe_mysql_option)
        }
        _ => false,
    };
    let plain = parse(
        dialect.as_ref(),
        &format!("CREATE TABLE {expected_relation} (id INT)"),
    )?;
    if !safe_options || header(edited) != header(plain) {
        return Err(INVALID);
    }
    Ok(canonical)
}

fn safe_mysql_option(option: &SqlOption) -> bool {
    match option {
        SqlOption::KeyValue {
            key,
            value: Expr::Identifier(value),
        } => {
            key.value.eq_ignore_ascii_case("DEFAULT CHARACTER SET")
                && value
                    .value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        }
        SqlOption::NamedParenthesizedList(engine) => {
            engine.key.value.eq_ignore_ascii_case("ENGINE")
                && engine.values.is_empty()
                && engine
                    .name
                    .as_ref()
                    .is_some_and(|name| name.value.eq_ignore_ascii_case("innodb"))
        }
        SqlOption::Comment(CommentDef::WithEq(comment) | CommentDef::WithoutEq(comment)) => {
            !comment.contains('\'')
        }
        _ => false,
    }
}

fn canonical_sql(dialect: &dyn Dialect, edited: &CreateTable) -> Result<String, &'static str> {
    // Do not pass through comments or dialect-specific literal escapes. The
    // serialized statement must also parse back to the same SQL shape.
    let sql = format!("{edited:#}");
    if sql.contains('\\') || parse(dialect, &sql)?.to_string() != edited.to_string() {
        return Err(INVALID);
    }
    Ok(sql)
}

fn parse(dialect: &dyn Dialect, sql: &str) -> Result<CreateTable, &'static str> {
    if sql.is_empty() || sql.len() > 256 * 1024 || sql.contains('\0') {
        return Err(INVALID);
    }
    let mut parsed = Parser::parse_sql(dialect, sql).map_err(|_| INVALID)?;
    if parsed.len() != 1 {
        return Err(INVALID);
    }
    match parsed.pop() {
        Some(Statement::CreateTable(create)) if !create.columns.is_empty() => Ok(create),
        _ => Err(INVALID),
    }
}

fn scope_name(
    dialect: &dyn Dialect,
    relation: &str,
    edited: &mut CreateTable,
) -> Result<(), &'static str> {
    let expected = parse(dialect, &format!("CREATE TABLE {relation} (id INTEGER)"))?.name;
    let matches = expected.0.len() == edited.name.0.len()
        && expected
            .0
            .iter()
            .zip(&edited.name.0)
            .all(|(expected, actual)| {
                let Some(expected) = expected.as_ident() else {
                    return false;
                };
                let Some(actual) = actual.as_ident() else {
                    return false;
                };
                expected.value == actual.value
                    && (actual.quote_style.is_some()
                        || actual.value == actual.value.to_ascii_lowercase())
            });
    if !matches {
        return Err(INVALID);
    }
    edited.name = expected;
    Ok(())
}

fn header(mut table: CreateTable) -> String {
    table.columns.clear();
    table.constraints.clear();
    table.to_string()
}

fn validate_columns(
    edited: &mut CreateTable,
    generated: Option<&CreateTable>,
) -> Result<(), &'static str> {
    let mut names = HashSet::new();
    for column in &mut edited.columns {
        if !names.insert(column.name.value.to_ascii_lowercase()) {
            return Err(INVALID);
        }
        let baseline = generated.and_then(|generated| {
            generated
                .columns
                .iter()
                .find(|old| old.name.value == column.name.value)
        });
        if let Some(old) = baseline {
            column.name = old.name.clone();
        }
        let typ = column.data_type.to_string();
        if !baseline.is_some_and(|old| old.data_type.to_string() == typ)
            && canonical_transfer_column_type(&typ).is_err()
        {
            return Err(INVALID);
        }
        for option in &column.options {
            let rendered = option.to_string();
            let unchanged = baseline.is_some_and(|old| {
                old.options
                    .iter()
                    .any(|option| option.to_string() == rendered)
            });
            if !unchanged && !safe_column_option(&option.option) {
                return Err(INVALID);
            }
        }
    }
    if let Some(generated) = generated {
        // Indexes and inserts still use the reviewed mappings. Do not permit edits
        // to drop or rename one of the generated columns.
        if generated.columns.iter().any(|column| {
            !edited
                .columns
                .iter()
                .any(|new| new.name.value == column.name.value)
        }) {
            return Err(INVALID);
        }
    }
    for constraint in &edited.constraints {
        let rendered = constraint.to_string();
        let unchanged = generated.is_some_and(|generated| {
            generated
                .constraints
                .iter()
                .any(|old| old.to_string() == rendered)
        });
        if !unchanged && !safe_table_constraint(constraint) {
            return Err(INVALID);
        }
    }
    Ok(())
}

fn safe_column_option(option: &ColumnOption) -> bool {
    match option {
        ColumnOption::Null | ColumnOption::NotNull | ColumnOption::Unique { .. } => true,
        ColumnOption::Default(expr) => safe_expr(expr, false) || current_timestamp(expr),
        ColumnOption::Check(expr) => safe_expr(expr, true),
        ColumnOption::Comment(value) => !value.contains('\\'),
        ColumnOption::DialectSpecific(tokens) => {
            matches!(tokens.as_slice(), [Token::Word(word)] if
                word.value.eq_ignore_ascii_case("AUTO_INCREMENT")
                    || word.value.eq_ignore_ascii_case("AUTOINCREMENT"))
        }
        ColumnOption::Generated {
            sequence_options,
            generation_expr,
            ..
        } => sequence_options.as_ref().is_none_or(Vec::is_empty) && generation_expr.is_none(),
        _ => false,
    }
}

fn safe_table_constraint(constraint: &TableConstraint) -> bool {
    match constraint {
        TableConstraint::Check { expr, .. } => safe_expr(expr, true),
        TableConstraint::PrimaryKey {
            columns,
            index_options,
            ..
        }
        | TableConstraint::Unique {
            columns,
            index_options,
            ..
        } => {
            index_options.is_empty()
                && columns.iter().all(|column| {
                    matches!(column.column.expr, Expr::Identifier(_))
                        && column.operator_class.is_none()
                })
        }
        _ => false,
    }
}

fn safe_expr(expr: &Expr, allow_columns: bool) -> bool {
    match expr {
        Expr::Value(value) => match &value.value {
            Value::Number(_, _) | Value::Boolean(_) | Value::Null => true,
            Value::SingleQuotedString(text) => !text.contains('\\'),
            _ => false,
        },
        Expr::Identifier(_) => allow_columns,
        Expr::Nested(expr) | Expr::IsNull(expr) | Expr::IsNotNull(expr) => {
            safe_expr(expr, allow_columns)
        }
        Expr::UnaryOp { op, expr } => {
            matches!(
                op,
                UnaryOperator::Plus | UnaryOperator::Minus | UnaryOperator::Not
            ) && safe_expr(expr, allow_columns)
        }
        Expr::BinaryOp { left, op, right } => {
            matches!(
                op,
                BinaryOperator::Plus
                    | BinaryOperator::Minus
                    | BinaryOperator::Multiply
                    | BinaryOperator::Divide
                    | BinaryOperator::Modulo
                    | BinaryOperator::Eq
                    | BinaryOperator::NotEq
                    | BinaryOperator::Gt
                    | BinaryOperator::GtEq
                    | BinaryOperator::Lt
                    | BinaryOperator::LtEq
                    | BinaryOperator::And
                    | BinaryOperator::Or
            ) && safe_expr(left, allow_columns)
                && safe_expr(right, allow_columns)
        }
        _ => false,
    }
}

fn current_timestamp(expr: &Expr) -> bool {
    let text = expr.to_string();
    ["CURRENT_TIMESTAMP", "CURRENT_DATE", "CURRENT_TIME"]
        .iter()
        .any(|builtin| text.eq_ignore_ascii_case(builtin))
}
