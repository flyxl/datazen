//! Stable SQL filter vocabulary shared by client and execution contracts.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterConnector {
    #[default]
    And,
    Or,
}

impl FilterConnector {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

/// How the search value must match a column's value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    /// The value appears anywhere in the column (`%value%`).
    #[default]
    Contains,
    /// The column equals the value.
    Exact,
    /// The column starts with the value (`value%`).
    Prefix,
    /// The column ends with the value (`%value`).
    Suffix,
    /// The value appears nowhere in the column (`NOT LIKE %value%`, DBR-03).
    ///
    /// The negation is **per column** (`NOT LIKE`), and it distributes over
    /// the columns the way negation distributes over a disjunction: a row
    /// matches only when **every** searched column lacks the value, so the
    /// conditions join with `AND` — `NOT (a LIKE p OR b LIKE p)` is
    /// `a NOT LIKE p AND b NOT LIKE p`, never an `OR` of negations (that
    /// would count a row whose `a` holds the value because its `b` does not).
    /// A NULL cell is not an answer (three-valued logic): such a row does not
    /// count as "lacking" the value either.
    #[serde(rename = "notContains")]
    NotContains,
}

/// Expected number of operands for a SQL filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiteralArity {
    None,
    One,
    Two,
    Many,
}

// Keep each variant, its wire spelling, and its capability group together.
macro_rules! operators {
    (
        existing {$($existing:ident => $existing_id:literal,)+}
        shared {$($shared:ident => $shared_id:literal,)+}
        dialect {$($dialect:ident => $dialect_id:literal,)+}
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum FilterOperator {
            $(#[serde(rename = $existing_id)] $existing,)+
            $(#[serde(rename = $shared_id)] $shared,)+
            $(#[serde(rename = $dialect_id)] $dialect,)+
        }

        impl FilterOperator {
            pub const SHARED_IDS: &'static [&'static str] = &[$($existing_id,)+ $($shared_id,)+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$existing => $existing_id,)+
                    $(Self::$shared => $shared_id,)+
                    $(Self::$dialect => $dialect_id,)+
                }
            }

            pub const fn is_dialect_specific(self) -> bool {
                matches!(self, $(Self::$dialect)|+)
            }
        }

        pub const EXISTING_FILTER_OPERATORS: &[FilterOperator] = &[$(FilterOperator::$existing,)+];
        pub const SHARED_FILTER_OPERATORS: &[FilterOperator] =
            &[$(FilterOperator::$existing,)+ $(FilterOperator::$shared,)+];
        pub const DIALECT_FILTER_OPERATORS: &[FilterOperator] = &[$(FilterOperator::$dialect,)+];
    };
}

operators! {
    existing {
        Eq => "eq",
        Ne => "ne",
        Gt => "gt",
        Lt => "lt",
        Gte => "gte",
        Lte => "lte",
        Like => "like",
        In => "in",
        IsNull => "isNull",
        IsNotNull => "isNotNull",
    }
    shared {
        NotIn => "notIn",
        Between => "between",
        NotBetween => "notBetween",
        Contains => "contains",
        NotContains => "notContains",
        StartsWith => "startsWith",
        EndsWith => "endsWith",
        IsEmpty => "isEmpty",
        IsNotEmpty => "isNotEmpty",
    }
    dialect {
        Regex => "regex",
        NotRegex => "notRegex",
        JsonContains => "jsonContains",
    }
}

impl FilterOperator {
    pub const fn literal_arity(self) -> LiteralArity {
        match self {
            Self::IsNull | Self::IsNotNull | Self::IsEmpty | Self::IsNotEmpty => LiteralArity::None,
            Self::Between | Self::NotBetween => LiteralArity::Two,
            Self::In | Self::NotIn => LiteralArity::Many,
            _ => LiteralArity::One,
        }
    }
}

/// Strict structured source-filter condition shared by migration clients and Core.
/// The value representation is supplied by the caller; the leaf has no JSON
/// dependency, driver behavior, or execution policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[serde(bound(deserialize = "V: Deserialize<'de> + Default"))]
pub struct Condition<V> {
    pub column: String,
    pub operator: FilterOperator,
    #[serde(default)]
    pub value: V,
}
