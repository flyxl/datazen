use super::filter_types::{FilterCondition, FilterValue};
use super::filter_values::{to_pair, to_tokens};
use crate::support::cell_types::{resolve_cell_type, CellType, CellTypeHints};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterValueInputKind {
    None,
    Single,
    Pair,
    Tokens,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOperatorGroup {
    Compare,
    Pattern,
    Set,
    Null,
    Empty,
    Dialect,
}

#[derive(Clone, Copy, Debug)]
pub struct FilterOperatorMeta {
    pub id: &'static str,
    pub value_input: FilterValueInputKind,
    pub dialect: bool,
    pub group: FilterOperatorGroup,
    pub escapes_like_pattern: bool,
}

impl FilterOperatorMeta {
    pub fn cell_types(&self) -> Vec<CellType> {
        cell_types_for_operator(self.id)
    }
}

#[derive(Clone, Copy)]
enum AppliesTo {
    All,
    Ordered,
    Range,
    List,
    Text,
    Json,
}

impl AppliesTo {
    fn includes(self, cell: CellType) -> bool {
        use CellType::*;
        match self {
            Self::All => true,
            Self::Ordered => matches!(cell, Text | Unknown | Number | Date | Time | DateTime),
            Self::Range => matches!(cell, Number | Date | Time | DateTime),
            Self::List => matches!(cell, Text | Unknown | Number | Enum | Uuid),
            Self::Text => matches!(cell, Text | Unknown),
            Self::Json => cell == Json,
        }
    }
}

struct Rule {
    meta: FilterOperatorMeta,
    applies_to: AppliesTo,
}

const fn rule(
    operator: datazen_ui_api::FilterOperator,
    value_input: FilterValueInputKind,
    group: FilterOperatorGroup,
    escapes_like_pattern: bool,
    applies_to: AppliesTo,
) -> Rule {
    Rule {
        meta: FilterOperatorMeta {
            id: operator.as_str(),
            value_input,
            dialect: matches!(group, FilterOperatorGroup::Dialect),
            group,
            escapes_like_pattern,
        },
        applies_to,
    }
}

static OPERATORS: &[Rule] = {
    use datazen_ui_api::FilterOperator as Op;
    use AppliesTo::*;
    use FilterOperatorGroup::*;
    use FilterValueInputKind::{None, Pair, Single, Tokens};
    &[
        rule(Op::Eq, Single, Compare, false, All),
        rule(Op::Ne, Single, Compare, false, All),
        rule(Op::Gt, Single, Compare, false, Ordered),
        rule(Op::Lt, Single, Compare, false, Ordered),
        rule(Op::Gte, Single, Compare, false, Ordered),
        rule(Op::Lte, Single, Compare, false, Ordered),
        rule(Op::Between, Pair, Compare, false, Range),
        rule(Op::NotBetween, Pair, Compare, false, Range),
        rule(Op::Like, Single, Pattern, false, Text),
        rule(Op::Contains, Single, Pattern, true, Text),
        rule(Op::NotContains, Single, Pattern, true, Text),
        rule(Op::StartsWith, Single, Pattern, true, Text),
        rule(Op::EndsWith, Single, Pattern, true, Text),
        rule(Op::In, Tokens, Set, false, List),
        rule(Op::NotIn, Tokens, Set, false, List),
        rule(Op::IsNull, None, Null, false, All),
        rule(Op::IsNotNull, None, Null, false, All),
        rule(Op::IsEmpty, None, Empty, false, Text),
        rule(Op::IsNotEmpty, None, Empty, false, Text),
        rule(Op::Regex, Single, Dialect, false, Text),
        rule(Op::NotRegex, Single, Dialect, false, Text),
        rule(Op::JsonContains, Single, Dialect, false, Json),
    ]
};

fn operator_rule(id: &str) -> Option<&'static Rule> {
    OPERATORS.iter().find(|rule| rule.meta.id == id)
}

pub fn filter_operator_meta(id: &str) -> Option<&'static FilterOperatorMeta> {
    operator_rule(id).map(|rule| &rule.meta)
}

const ALL_CELL_TYPES: [CellType; 11] = [
    CellType::Text,
    CellType::Enum,
    CellType::Number,
    CellType::Bool,
    CellType::Date,
    CellType::Time,
    CellType::DateTime,
    CellType::Json,
    CellType::Bytes,
    CellType::Uuid,
    CellType::Unknown,
];

pub fn cell_types_for_operator(operator: &str) -> Vec<CellType> {
    let Some(rule) = operator_rule(operator) else {
        return Vec::new();
    };
    ALL_CELL_TYPES
        .into_iter()
        .filter(|&cell| rule.applies_to.includes(cell))
        .collect()
}

pub fn operators_for_column(
    data_type: Option<&str>,
    supported: &[&str],
    hints: Option<&CellTypeHints>,
) -> Vec<&'static str> {
    let cell = resolve_cell_type(data_type, hints);
    OPERATORS
        .iter()
        .filter(|rule| rule.applies_to.includes(cell) && supported.contains(&rule.meta.id))
        .map(|rule| rule.meta.id)
        .collect()
}

pub fn value_input_for(operator: &str) -> FilterValueInputKind {
    filter_operator_meta(operator)
        .map(|meta| meta.value_input)
        .unwrap_or(FilterValueInputKind::Single)
}

pub fn normalize_operator_for_column(
    current: &'static str,
    data_type: Option<&str>,
    supported: &[&str],
    hints: Option<&CellTypeHints>,
) -> &'static str {
    let allowed = operators_for_column(data_type, supported, hints);
    if allowed.contains(&current) {
        return current;
    }
    if allowed.contains(&"eq") {
        return "eq";
    }
    allowed.first().copied().unwrap_or(current)
}

fn as_text(value: &FilterValue) -> String {
    match value {
        FilterValue::Single(text) => text.clone(),
        FilterValue::None | FilterValue::Pair(_, _) | FilterValue::Tokens(_) => String::new(),
    }
}

pub fn convert_filter_value(
    from: FilterValueInputKind,
    to: FilterValueInputKind,
    value: &FilterValue,
) -> FilterValue {
    if from == to {
        return value.clone();
    }
    if to == FilterValueInputKind::None || from == FilterValueInputKind::None {
        return value.clone();
    }

    match to {
        FilterValueInputKind::Tokens => {
            let tokens = if from == FilterValueInputKind::Pair {
                let (lower, upper) = to_pair(value);
                [lower, upper]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect()
            } else {
                to_tokens(value)
            };
            FilterValue::Tokens(tokens)
        }
        FilterValueInputKind::Pair => {
            let (lower, upper) = if from == FilterValueInputKind::Tokens {
                let tokens = to_tokens(value);
                (
                    tokens.first().cloned().unwrap_or_default(),
                    tokens.get(1).cloned().unwrap_or_default(),
                )
            } else {
                (as_text(value), String::new())
            };
            FilterValue::Pair(lower, upper)
        }
        FilterValueInputKind::Single => {
            if from == FilterValueInputKind::Tokens {
                FilterValue::Single(to_tokens(value).join(", "))
            } else if from == FilterValueInputKind::Pair {
                FilterValue::Single(to_pair(value).0)
            } else {
                value.clone()
            }
        }
        FilterValueInputKind::None => value.clone(),
    }
}

pub fn is_complete_filter(filter: &FilterCondition) -> bool {
    complete(filter, Validation::Editing)
}

pub(crate) fn complete_for_table(filter: &FilterCondition) -> bool {
    complete(filter, Validation::Submission)
}

#[derive(PartialEq, Eq)]
enum Validation {
    Editing,
    Submission,
}

fn complete(filter: &FilterCondition, validation: Validation) -> bool {
    use FilterValueInputKind as Kind;
    if filter.column.is_empty() {
        return false;
    }
    let kind = value_input_for(filter.operator);
    let filled = |s: &str| !s.trim().is_empty();
    match (&filter.value, kind) {
        (_, Kind::None) => true,
        (FilterValue::None, _) => false,
        (FilterValue::Single(s), Kind::Pair) => {
            let mut parts = s.split(',');
            parts.next().is_some_and(filled)
                && parts.next().is_some_and(filled)
                && parts.next().is_none()
        }
        (FilterValue::Single(s), Kind::Tokens) => s.split(',').any(filled),
        (FilterValue::Single(s), Kind::Single) => !s.is_empty(),
        (FilterValue::Pair(a, b), _) => {
            (validation == Validation::Editing && kind != Kind::Pair) || (filled(a) && filled(b))
        }
        (FilterValue::Tokens(list), Kind::Pair) => {
            list.len() == 2 && list.iter().all(|s| filled(s))
        }
        (FilterValue::Tokens(list), _) => {
            (validation == Validation::Editing && kind == Kind::Single) || !list.is_empty()
        }
    }
}
