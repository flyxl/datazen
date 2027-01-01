#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqlFunctionCompletion {
    pub label: String,
    pub completion_type: String,
    pub apply: String,
}

pub const SQL_COMPLETION_KEYWORDS: [(&str, &str, &str); 2] = [
    ("CASE", "keyword", "CASE "),
    ("EXISTS", "keyword", "EXISTS ("),
];

pub const DEFAULT_SQL_COMPLETION_DIALECT: &str = "standard";

pub fn keyword_completions() -> Vec<SqlFunctionCompletion> {
    SQL_COMPLETION_KEYWORDS
        .iter()
        .map(|(label, completion_type, apply)| SqlFunctionCompletion {
            label: (*label).to_owned(),
            completion_type: (*completion_type).to_owned(),
            apply: (*apply).to_owned(),
        })
        .collect()
}

pub fn sql_function_completions<F>(
    database_type: Option<&str>,
    build_function_completions: F,
) -> Vec<SqlFunctionCompletion>
where
    F: Fn(Option<&str>) -> Vec<SqlFunctionCompletion>,
{
    let mut completions = build_function_completions(database_type);
    completions.extend(keyword_completions());
    completions
}

#[cfg(test)]
mod tests;
