
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteStyle {
    None,
    Double,
    Backtick,
    Bracket,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldCase {
    Lower,
    Upper,
    Preserve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectionAliasVisibility {
    SelectOnly,
    OrderGroup,
    Broad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParameterPolicy {
    pub at_named: bool,
    pub question: bool,
    pub dollar_positional: bool,
    pub dollar_named: bool,
    pub template: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SqlDialectProfile {
    pub quote_style: QuoteStyle,
    pub fold_case: FoldCase,
    pub projection_alias_visibility: ProjectionAliasVisibility,
    pub parameter_policy: ParameterPolicy,
    pub reserved_keywords: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeclaredParameterPolicy {
    pub at_named: Option<bool>,
    pub question: Option<bool>,
    pub dollar_positional: Option<bool>,
    pub dollar_named: Option<bool>,
    pub template: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeclaredSqlDialectProfile {
    pub quote_style: Option<QuoteStyle>,
    pub fold_case: Option<FoldCase>,
    pub projection_alias_visibility: Option<ProjectionAliasVisibility>,
    pub parameter_policy: DeclaredParameterPolicy,
    pub reserved_keywords: Option<Vec<String>>,
}

pub const STANDARD_DIALECT_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Double,
    fold_case: FoldCase::Lower,
    projection_alias_visibility: ProjectionAliasVisibility::SelectOnly,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: false,
        dollar_positional: true,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const SQLITE_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Double,
    fold_case: FoldCase::Lower,
    projection_alias_visibility: ProjectionAliasVisibility::SelectOnly,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: true,
        dollar_positional: false,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const MYSQL_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Backtick,
    fold_case: FoldCase::Lower,
    projection_alias_visibility: ProjectionAliasVisibility::OrderGroup,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: true,
        dollar_positional: false,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const SQLSERVER_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Bracket,
    fold_case: FoldCase::Preserve,
    projection_alias_visibility: ProjectionAliasVisibility::Broad,
    parameter_policy: ParameterPolicy {
        at_named: true,
        question: false,
        dollar_positional: false,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const DUCKDB_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Double,
    fold_case: FoldCase::Lower,
    projection_alias_visibility: ProjectionAliasVisibility::SelectOnly,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: true,
        dollar_positional: true,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const CLICKHOUSE_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Backtick,
    fold_case: FoldCase::Lower,
    projection_alias_visibility: ProjectionAliasVisibility::Broad,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: false,
        dollar_positional: false,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

const ORACLE_PROFILE: SqlDialectProfile = SqlDialectProfile {
    quote_style: QuoteStyle::Double,
    fold_case: FoldCase::Upper,
    projection_alias_visibility: ProjectionAliasVisibility::Broad,
    parameter_policy: ParameterPolicy {
        at_named: false,
        question: false,
        dollar_positional: false,
        dollar_named: false,
        template: false,
    },
    reserved_keywords: None,
};

pub fn builtin_dialect_profile(key: &str) -> Option<&'static SqlDialectProfile> {
    match key {
        "standard" | "generic" | "postgresql" | "postgres" | "pg" => {
            Some(&STANDARD_DIALECT_PROFILE)
        }
        "sqlite" => Some(&SQLITE_PROFILE),
        "mysql" | "mariadb" => Some(&MYSQL_PROFILE),
        "sqlserver" | "mssql" => Some(&SQLSERVER_PROFILE),
        "duckdb" => Some(&DUCKDB_PROFILE),
        "clickhouse" => Some(&CLICKHOUSE_PROFILE),
        "oracle" => Some(&ORACLE_PROFILE),
        _ => None,
    }
}

pub fn normalize_declared_profile(declared: &DeclaredSqlDialectProfile) -> SqlDialectProfile {
    SqlDialectProfile {
        quote_style: declared.quote_style.unwrap_or(QuoteStyle::Double),
        fold_case: declared.fold_case.unwrap_or(FoldCase::Lower),
        projection_alias_visibility: declared
            .projection_alias_visibility
            .unwrap_or(ProjectionAliasVisibility::SelectOnly),
        parameter_policy: ParameterPolicy {
            at_named: declared.parameter_policy.at_named.unwrap_or(false),
            question: declared.parameter_policy.question.unwrap_or(false),
            dollar_positional: declared.parameter_policy.dollar_positional.unwrap_or(false),
            dollar_named: declared.parameter_policy.dollar_named.unwrap_or(false),
            template: declared.parameter_policy.template.unwrap_or(false),
        },
        reserved_keywords: declared.reserved_keywords.clone(),
    }
}

pub fn resolve_dialect_profile(
    dialect_id: &str,
    declared: Option<&DeclaredSqlDialectProfile>,
) -> SqlDialectProfile {
    let trimmed = dialect_id.trim().to_lowercase();
    let key = if trimmed.is_empty() {
        "standard"
    } else {
        trimmed.as_str()
    };
    match declared {
        Some(declared) => normalize_declared_profile(declared),
        None => builtin_dialect_profile(key)
            .cloned()
            .unwrap_or(STANDARD_DIALECT_PROFILE),
    }
}

pub fn list_builtin_dialect_profile_ids() -> &'static [&'static str] {
    &[
        "standard",
        "generic",
        "postgresql",
        "postgres",
        "pg",
        "sqlite",
        "mysql",
        "mariadb",
        "sqlserver",
        "mssql",
        "duckdb",
        "clickhouse",
        "oracle",
    ]
}

pub fn fold_identifier_for_dialect(
    value: &str,
    dialect_id: &str,
    declared: Option<&DeclaredSqlDialectProfile>,
) -> String {
    let profile = resolve_dialect_profile(dialect_id, declared);
    fold_identifier(value, &profile)
}

pub fn fold_identifier(value: &str, profile: &SqlDialectProfile) -> String {
    super::identifier_quoting::fold_identifier(value, profile.fold_case)
}
