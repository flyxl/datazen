use super::*;

fn column(name: &str, data_type: &str) -> ColumnSchema {
    ColumnSchema {
        name: name.to_owned(),
        data_type: data_type.to_owned(),
        nullable: false,
        default_value: None,
        is_primary_key: None,
        is_auto_increment: None,
        comment: None,
    }
}

#[test]
fn unicode_override_controls_searchability_in_any_column_filter() {
    let columns = [column("status", " état ")];
    let mut options = AnyColumnFilterOptions {
        hints: Some(CellTypeHints {
            overrides: vec![CellTypeRule {
                match_kind: CellTypeMatch::Exact,
                pattern: "ÉTAT",
                cell_type: CellType::Number,
            }],
            ..CellTypeHints::default()
        }),
        ..AnyColumnFilterOptions::default()
    };
    let text_only = expand_any_column_filter(&columns, "7", &options);
    assert_eq!(text_only.skipped_columns, ["status"]);
    assert!(text_only.conditions.is_empty());

    options.groups.push(ValueSearchTypeGroup::Number);
    let numeric = expand_any_column_filter(&columns, "7", &options);
    assert_eq!(numeric.searchable_columns, ["status"]);
    assert_eq!(numeric.conditions.len(), 1);
}

fn sample_columns() -> Vec<ColumnSchema> {
    vec![
        column("full_name", "VARCHAR(64)"),
        column("status", "enum('a','b')"),
        column("mystery", "USER-DEFINED"),
        column("amount", "INT"),
        column("created", "TIMESTAMP"),
        column("active", "BOOLEAN"),
        column("payload", "JSONB"),
        column("id", "UUID"),
        column("doc", "BLOB"),
    ]
}

fn contains(column: &str, value: &str, connector: Option<FilterConnector>) -> FilterCondition {
    FilterCondition {
        column: column.to_owned(),
        operator: FilterOperator::Contains,
        value: Some(Value::String(value.to_owned())),
        connector,
    }
}

// The default (no groups) scope: text/enum/unknown searchable, everything
// else skipped and reported. Conditions are OR-joined in schema order.
#[test]
fn default_scope_searches_text_enum_unknown_and_reports_the_skipped_columns() {
    let expanded = expand_any_column_filter(
        &sample_columns(),
        "alice",
        &AnyColumnFilterOptions::default(),
    );
    assert_eq!(
        expanded.searchable_columns,
        vec!["full_name", "status", "mystery"]
    );
    assert_eq!(
        expanded.skipped_columns,
        vec!["amount", "created", "active", "payload", "id", "doc"]
    );
    assert_eq!(
        expanded.conditions,
        vec![
            contains("full_name", "alice", None),
            contains("status", "alice", Some(FilterConnector::Or)),
            contains("mystery", "alice", Some(FilterConnector::Or)),
        ]
    );
    assert!(expanded
        .conditions
        .iter()
        .all(|condition| condition.operator == FilterOperator::Contains));
}

#[test]
fn every_emitted_connector_is_or_never_and_and_first_has_none() {
    let expanded =
        expand_any_column_filter(&sample_columns(), "x", &AnyColumnFilterOptions::default());
    assert_eq!(expanded.conditions[0].connector, None);
    assert_eq!(expanded.conditions.len(), 3);
    for condition in expanded.conditions.iter().skip(1) {
        assert_eq!(condition.connector, Some(FilterConnector::Or));
    }
}

// An empty value clears the filter (no conditions) but the classification
// is still reported so the pane can show its "N searchable / M skipped" hint.
#[test]
fn empty_and_whitespace_values_emit_no_conditions_but_keep_classification() {
    for value in ["", "   ", "\t\n", "\u{3000}"] {
        let expanded =
            expand_any_column_filter(&sample_columns(), value, &AnyColumnFilterOptions::default());
        assert!(expanded.conditions.is_empty(), "{value:?}");
        assert_eq!(expanded.searchable_columns.len(), 3);
        assert_eq!(expanded.skipped_columns.len(), 6);
    }
}

#[test]
fn the_trimmed_value_is_the_condition_operand() {
    for (input, expected) in [
        ("  alice  ", "alice"),
        ("\u{3000}alice\u{00A0}", "alice"),
        ("a b", "a b"),
    ] {
        let expanded = expand_any_column_filter(
            &[column("name", "text")],
            input,
            &AnyColumnFilterOptions::default(),
        );
        assert_eq!(
            expanded.conditions,
            vec![contains("name", expected, None)],
            "{input:?}"
        );
    }
}

#[test]
fn a_number_group_adds_numeric_columns_but_not_datetimes() {
    let expanded = expand_any_column_filter(
        &sample_columns(),
        "x",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Number],
            hints: None,
        },
    );
    assert_eq!(
        expanded.searchable_columns,
        vec!["full_name", "status", "mystery", "amount"]
    );
    assert_eq!(
        expanded.skipped_columns,
        vec!["created", "active", "payload", "id", "doc"]
    );
}

#[test]
fn a_datetime_group_adds_date_time_and_datetime_columns() {
    let expanded = expand_any_column_filter(
        &sample_columns(),
        "x",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Datetime],
            hints: None,
        },
    );
    assert_eq!(
        expanded.searchable_columns,
        vec!["full_name", "status", "mystery", "created"]
    );
    assert_eq!(
        expanded.skipped_columns,
        vec!["amount", "active", "payload", "id", "doc"]
    );
    // Date/time/datetime all join when the group is declared.
    let mixed = expand_any_column_filter(
        &[
            column("d", "date"),
            column("t", "time"),
            column("dt", "datetime"),
        ],
        "x",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Datetime],
            hints: None,
        },
    );
    assert_eq!(mixed.searchable_columns, vec!["d", "t", "dt"]);
    assert!(mixed.skipped_columns.is_empty());
}

#[test]
fn both_groups_add_every_declared_family() {
    let expanded = expand_any_column_filter(
        &sample_columns(),
        "x",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Number, ValueSearchTypeGroup::Datetime],
            hints: None,
        },
    );
    assert_eq!(
        expanded.searchable_columns,
        vec!["full_name", "status", "mystery", "amount", "created"]
    );
    assert_eq!(
        expanded.skipped_columns,
        vec!["active", "payload", "id", "doc"]
    );
    // The scope ladder is order-independent for a two-group set.
    let reversed = expand_any_column_filter(
        &sample_columns(),
        "x",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Datetime, ValueSearchTypeGroup::Number],
            hints: None,
        },
    );
    assert_eq!(expanded, reversed);
}

#[test]
fn skipped_columns_are_reported_not_silently_cast_into_a_condition() {
    let columns = [
        column("name", "text"),
        column("flag", "bool"),
        column("blob", "bytea"),
    ];
    let expanded = expand_any_column_filter(&columns, "needle", &AnyColumnFilterOptions::default());
    // The soft question is "any searchable column", not a hard filter on
    // the whole row: non-searchable columns stay visible in the report.
    assert_eq!(expanded.skipped_columns, vec!["flag", "blob"]);
    assert_eq!(expanded.conditions.len(), 1);
    assert_eq!(expanded.conditions[0].column, "name");
    assert_eq!(
        expanded.conditions[0].value,
        Some(Value::String("needle".into()))
    );
}

#[test]
fn driver_hints_change_searchability_without_a_cast() {
    let options = AnyColumnFilterOptions {
        groups: vec![],
        hints: Some(CellTypeHints {
            overrides: vec![
                CellTypeRule {
                    match_kind: CellTypeMatch::Token,
                    pattern: "timestamp",
                    cell_type: CellType::Bytes,
                },
                CellTypeRule {
                    match_kind: CellTypeMatch::Substring,
                    pattern: "bool",
                    cell_type: CellType::Text,
                },
            ],
            enum_types: vec![String::from("mystery")],
            ..CellTypeHints::default()
        }),
    };
    let expanded = expand_any_column_filter(
        &[
            column("created", "TIMESTAMP"),
            column("active", "BOOLEAN"),
            column("weird", "MYSTERY"),
        ],
        "x",
        &options,
    );
    // A dialect trap that calls `timestamp` a row-version removes that
    // column; a driver can also promote a type into the text set.
    assert_eq!(expanded.searchable_columns, vec!["active", "weird"]);
    assert_eq!(expanded.skipped_columns, vec!["created"]);
}

#[test]
fn unknown_and_blank_type_names_stay_in_the_text_set() {
    let expanded = expand_any_column_filter(
        &[
            column("weird", ""),
            column("dirty", "   "),
            column("aliased", "SOMETHING-NEW"),
        ],
        "x",
        &AnyColumnFilterOptions::default(),
    );
    assert_eq!(
        expanded.searchable_columns,
        vec!["weird", "dirty", "aliased"]
    );
    assert!(expanded.skipped_columns.is_empty());
}

#[test]
fn duplicate_column_names_are_kept_in_schema_order() {
    let expanded = expand_any_column_filter(
        &[column("dup", "text"), column("dup", "int")],
        "x",
        &AnyColumnFilterOptions::default(),
    );
    assert_eq!(expanded.searchable_columns, vec!["dup"]);
    assert_eq!(expanded.skipped_columns, vec!["dup"]);
    assert_eq!(expanded.conditions, vec![contains("dup", "x", None)]);
}

// The scope ladder is the React expression verbatim: an empty group list
// is text-only; number/datetime select their scopes; "non-empty without
// number" falls through to text+datetime.
#[test]
fn scope_ladder_matches_the_react_expression() {
    assert_eq!(scope_for_groups(&[]), ValueSearchTypeScope::Text);
    assert_eq!(
        scope_for_groups(&[ValueSearchTypeGroup::Number]),
        ValueSearchTypeScope::TextNumber
    );
    assert_eq!(
        scope_for_groups(&[ValueSearchTypeGroup::Datetime]),
        ValueSearchTypeScope::TextDatetime
    );
    assert_eq!(
        scope_for_groups(&[ValueSearchTypeGroup::Number, ValueSearchTypeGroup::Datetime,]),
        ValueSearchTypeScope::TextNumberDatetime
    );
}

#[test]
fn the_react_surface_is_reexported_at_the_crate_root() {
    use crate::{
        expand_any_column_filter, AnyColumnExpansion, AnyColumnFilterOptions, ValueSearchTypeGroup,
    };
    let expansion: AnyColumnExpansion = expand_any_column_filter(
        &[column("n", "text")],
        "v",
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Number],
            hints: None,
        },
    );
    assert_eq!(expansion.conditions.len(), 1);
}
