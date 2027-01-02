
mod name_pattern;

pub use name_pattern::{describe_name_pattern, match_name_pattern, validate_restricted_pattern};

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::timestamp_config::{read_nested_options, TimestampOptions};

pub const MAX_VALUE_PRESENTATION_RULES: usize = 20;
pub const MAX_PATTERN_LENGTH: usize = 128;
pub const MAX_RULE_NAME_LENGTH: usize = 64;
pub const MAX_MATCH_VALUE_LENGTH: usize = 128;


#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ValuePresentationNamePattern {
    Exact {
        value: String,
    },
    Regex {
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flags: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "P: Deserialize<'de>"))]
pub struct RuleConditions<P> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<P>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<P>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_type_name: Option<P>,
}

pub type ValuePresentationRuleMatch = RuleConditions<ValuePresentationNamePattern>;

impl<P> Default for RuleConditions<P> {
    fn default() -> Self {
        Self {
            connection_id: None,
            database: None,
            namespace: None,
            table: None,
            column: None,
            database_type_name: None,
        }
    }
}

impl<P> RuleConditions<P> {
    pub(crate) fn matches(
        &self,
        ctx: &ValuePresentationRuleContext<'_>,
        test: fn(&P, &str) -> bool,
    ) -> bool {
        let exact = |expected: &Option<String>, actual: Option<&str>| {
            expected.is_none() || expected.as_deref() == actual
        };
        let pattern = |expected: &Option<P>, actual: Option<&str>| {
            expected
                .as_ref()
                .is_none_or(|p| actual.is_some_and(|name| test(p, name)))
        };
        exact(&self.connection_id, ctx.connection_id)
            && exact(&self.database, ctx.database)
            && exact(&self.namespace, ctx.namespace)
            && pattern(&self.table, ctx.table)
            && pattern(&self.column, Some(ctx.column))
            && pattern(&self.database_type_name, ctx.database_type_name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValuePresentationRule {
    pub name: String,
    pub enabled: bool,
    #[serde(rename = "match")]
    pub r#match: ValuePresentationRuleMatch,
    pub options: TimestampOptions,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ValuePresentationRuleContext<'a> {
    pub connection_id: Option<&'a str>,
    pub database: Option<&'a str>,
    pub namespace: Option<&'a str>,
    pub table: Option<&'a str>,
    pub column: &'a str,
    pub database_type_name: Option<&'a str>,
}

pub use super::contracts::ConfigValidationProblem as ValuePresentationRuleProblem;

#[derive(Debug, PartialEq)]
pub enum ValuePresentationRuleValidation {
    Ok(Box<ValuePresentationRule>),
    Err(Vec<ValuePresentationRuleProblem>),
}


fn read_identifier_value(
    value: Option<&serde_json::Value>,
    path: &str,
    limit: usize,
    problems: &mut Vec<ValuePresentationRuleProblem>,
) -> Option<String> {
    let text = match value {
        Some(serde_json::Value::String(text)) => text,
        _ => {
            problems.push(ValuePresentationRuleProblem::new(path, "expected a string"));
            return None;
        }
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        problems.push(ValuePresentationRuleProblem::new(path, "must not be empty"));
        return None;
    }
    if trimmed.chars().any(char::is_whitespace) {
        problems.push(ValuePresentationRuleProblem::new(
            path,
            "must not contain whitespace",
        ));
        return None;
    }
    if trimmed.chars().count() > limit {
        problems.push(ValuePresentationRuleProblem::new(
            path,
            &format!("must be at most {limit} characters"),
        ));
        return None;
    }
    Some(trimmed.to_string())
}


fn read_name_pattern(
    value: Option<&serde_json::Value>,
    path: &str,
    problems: &mut Vec<ValuePresentationRuleProblem>,
) -> Option<ValuePresentationNamePattern> {
    let object = match value {
        Some(serde_json::Value::Object(map)) => map,
        _ => {
            problems.push(ValuePresentationRuleProblem::new(
                path,
                "expected an object",
            ));
            return None;
        }
    };
    let before = problems.len();
    let mut pattern: Option<ValuePresentationNamePattern> = None;
    match object.get("kind").and_then(serde_json::Value::as_str) {
        Some("exact") => {
            if let Some(exact) = read_identifier_value(
                object.get("value"),
                &format!("{path}.value"),
                MAX_MATCH_VALUE_LENGTH,
                problems,
            ) {
                pattern = Some(ValuePresentationNamePattern::Exact { value: exact });
            }
            for key in object.keys() {
                if key != "kind" && key != "value" {
                    problems.push(ValuePresentationRuleProblem::new(
                        &format!("{path}.{key}"),
                        "unknown field",
                    ));
                }
            }
        }
        Some("regex") => {
            match object.get("source") {
                Some(serde_json::Value::String(source)) => {
                    let source = source.trim();
                    let flags: Option<Option<String>> = match object.get("flags") {
                        None => Some(None),
                        Some(serde_json::Value::String(flags)) => Some(Some(flags.clone())),
                        Some(_) => {
                            problems.push(ValuePresentationRuleProblem::new(
                                &format!("{path}.flags"),
                                "expected a string",
                            ));
                            None
                        }
                    };
                    if let Some(flags) = flags {
                        match validate_restricted_pattern(source, flags.as_deref()) {
                            Err(reason) => problems.push(ValuePresentationRuleProblem::new(
                                &format!("{path}.source"),
                                &reason,
                            )),
                            Ok(()) => {
                                pattern = Some(match flags.as_deref() {
                                    None | Some("") => ValuePresentationNamePattern::Regex {
                                        source: source.to_string(),
                                        flags: None,
                                    },
                                    _ => ValuePresentationNamePattern::Regex {
                                        source: source.to_string(),
                                        flags,
                                    },
                                });
                            }
                        }
                    }
                }
                _ => problems.push(ValuePresentationRuleProblem::new(
                    &format!("{path}.source"),
                    "expected a string",
                )),
            }
            for key in object.keys() {
                if key != "kind" && key != "source" && key != "flags" {
                    problems.push(ValuePresentationRuleProblem::new(
                        &format!("{path}.{key}"),
                        "unknown field",
                    ));
                }
            }
        }
        _ => problems.push(ValuePresentationRuleProblem::new(
            &format!("{path}.kind"),
            "expected \"exact\" or \"regex\"",
        )),
    }
    if problems.len() > before {
        None
    } else {
        pattern
    }
}

fn read_rule_match(
    value: Option<&serde_json::Value>,
    problems: &mut Vec<ValuePresentationRuleProblem>,
) -> Option<ValuePresentationRuleMatch> {
    let object = match value {
        Some(serde_json::Value::Object(map)) => map,
        _ => {
            problems.push(ValuePresentationRuleProblem::new(
                "match",
                "expected an object",
            ));
            return None;
        }
    };
    let mut r#match = ValuePresentationRuleMatch::default();
    let mut has_condition = false;
    for (key, field) in [
        ("connectionId", &mut r#match.connection_id),
        ("database", &mut r#match.database),
        ("namespace", &mut r#match.namespace),
    ] {
        if let Some(value) = object.get(key) {
            has_condition = true;
            *field = read_identifier_value(
                Some(value),
                &format!("match.{key}"),
                MAX_MATCH_VALUE_LENGTH,
                problems,
            );
        }
    }
    for (key, field) in [
        ("table", &mut r#match.table),
        ("column", &mut r#match.column),
        ("databaseTypeName", &mut r#match.database_type_name),
    ] {
        if let Some(value) = object.get(key) {
            has_condition = true;
            *field = read_name_pattern(Some(value), &format!("match.{key}"), problems);
        }
    }
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "connectionId" | "database" | "namespace" | "table" | "column" | "databaseTypeName"
        ) {
            problems.push(ValuePresentationRuleProblem::new(
                &format!("match.{key}"),
                "unknown field",
            ));
        }
    }
    if !has_condition {
        problems.push(ValuePresentationRuleProblem::new(
            "match",
            "at least one match condition is required",
        ));
    }
    if !problems.is_empty() {
        return None;
    }
    Some(r#match)
}

pub fn validate_value_presentation_rule(
    input: &serde_json::Value,
) -> ValuePresentationRuleValidation {
    let Some(object) = input.as_object() else {
        return ValuePresentationRuleValidation::Err(vec![ValuePresentationRuleProblem::new(
            "",
            "expected an object",
        )]);
    };
    let mut problems: Vec<ValuePresentationRuleProblem> = Vec::new();

    let name = read_identifier_value(
        object.get("name"),
        "name",
        MAX_RULE_NAME_LENGTH,
        &mut problems,
    );
    let enabled = object.get("enabled").and_then(serde_json::Value::as_bool);
    if enabled.is_none() {
        problems.push(ValuePresentationRuleProblem::new(
            "enabled",
            "expected a boolean",
        ));
    }

    let r#match = read_rule_match(object.get("match"), &mut problems);

    let options = read_nested_options(object.get("options"), &mut problems);

    for key in object.keys() {
        if !matches!(key.as_str(), "name" | "enabled" | "match" | "options") {
            problems.push(ValuePresentationRuleProblem::new(key, "unknown field"));
        }
    }

    match (name, enabled, r#match, options) {
        (Some(name), Some(enabled), Some(r#match), Some(options)) if problems.is_empty() => {
            ValuePresentationRuleValidation::Ok(Box::new(ValuePresentationRule {
                name,
                enabled,
                r#match,
                options,
            }))
        }
        _ => ValuePresentationRuleValidation::Err(problems),
    }
}

pub fn validate_value_presentation_rules(input: &serde_json::Value) -> Vec<ValuePresentationRule> {
    let Some(entries) = input.as_array() else {
        return Vec::new();
    };
    let mut rules: Vec<ValuePresentationRule> = Vec::new();
    for entry in entries {
        if rules.len() >= MAX_VALUE_PRESENTATION_RULES {
            break;
        }
        if let ValuePresentationRuleValidation::Ok(rule) = validate_value_presentation_rule(entry) {
            rules.push(*rule);
        }
    }
    rules
}

pub fn find_duplicate_rule_name(
    rules: &[ValuePresentationRule],
    ignore_index: Option<usize>,
) -> Option<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    for (index, rule) in rules.iter().enumerate() {
        if Some(index) == ignore_index {
            continue;
        }
        if !seen.insert(rule.name.as_str()) {
            return Some(rule.name.clone());
        }
    }
    None
}


pub fn match_value_presentation_rule(
    rule: &ValuePresentationRule,
    context: &ValuePresentationRuleContext<'_>,
) -> bool {
    rule.r#match.matches(context, match_name_pattern)
}

pub fn find_first_matching_rule<'a>(
    rules: &'a [ValuePresentationRule],
    context: &ValuePresentationRuleContext<'_>,
) -> Option<&'a ValuePresentationRule> {
    rules
        .iter()
        .filter(|rule| rule.enabled)
        .find(|rule| match_value_presentation_rule(rule, context))
}

pub fn describe_rule_match(r#match: &ValuePresentationRuleMatch) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(connection) = &r#match.connection_id {
        parts.push(format!("connection={connection}"));
    }
    if let Some(database) = &r#match.database {
        parts.push(format!("database={database}"));
    }
    if let Some(namespace) = &r#match.namespace {
        parts.push(format!("schema={namespace}"));
    }
    if let Some(table) = &r#match.table {
        parts.push(format!("table={}", describe_name_pattern(table)));
    }
    if let Some(column) = &r#match.column {
        parts.push(format!("column={}", describe_name_pattern(column)));
    }
    if let Some(type_name) = &r#match.database_type_name {
        parts.push(format!("type={}", describe_name_pattern(type_name)));
    }
    parts.join(", ")
}
