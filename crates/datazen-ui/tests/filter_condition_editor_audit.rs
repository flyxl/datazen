//! Shared operator, value, completion and translation contracts.

use datazen_ui::components::filter::{
    cell_types_for_operator, convert_filter_value, filter_operator_meta, is_complete_filter,
    normalize_operator_for_column, operators_for_column, to_pair, to_tokens, value_input_for,
    FilterCondition, FilterOperatorGroup, FilterValue, FilterValueInputKind,
};
use datazen_ui::i18n::has;
use datazen_ui::support::cell_types::CellType;

// ---------------------------------------------------------------------------
// 1. The locally-ported contracts must match the React tables exactly.
// ---------------------------------------------------------------------------

#[test]
fn operator_meta_table_matches_the_react_table_for_all_22_operators() {
    // (operator, value kind, group, escapes_like_pattern) — transcribed from
    // packages/frontend/src/lib/filterOperators.ts FILTER_OPERATOR_META.
    use FilterOperatorGroup as G;
    let expected: &[(&str, FilterValueInputKind, FilterOperatorGroup, bool)] = &[
        ("eq", FilterValueInputKind::Single, G::Compare, false),
        ("ne", FilterValueInputKind::Single, G::Compare, false),
        ("gt", FilterValueInputKind::Single, G::Compare, false),
        ("lt", FilterValueInputKind::Single, G::Compare, false),
        ("gte", FilterValueInputKind::Single, G::Compare, false),
        ("lte", FilterValueInputKind::Single, G::Compare, false),
        ("between", FilterValueInputKind::Pair, G::Compare, false),
        ("notBetween", FilterValueInputKind::Pair, G::Compare, false),
        ("like", FilterValueInputKind::Single, G::Pattern, false),
        ("contains", FilterValueInputKind::Single, G::Pattern, true),
        (
            "notContains",
            FilterValueInputKind::Single,
            G::Pattern,
            true,
        ),
        ("startsWith", FilterValueInputKind::Single, G::Pattern, true),
        ("endsWith", FilterValueInputKind::Single, G::Pattern, true),
        ("in", FilterValueInputKind::Tokens, G::Set, false),
        ("notIn", FilterValueInputKind::Tokens, G::Set, false),
        ("isNull", FilterValueInputKind::None, G::Null, false),
        ("isNotNull", FilterValueInputKind::None, G::Null, false),
        ("isEmpty", FilterValueInputKind::None, G::Empty, false),
        ("isNotEmpty", FilterValueInputKind::None, G::Empty, false),
        ("regex", FilterValueInputKind::Single, G::Dialect, false),
        ("notRegex", FilterValueInputKind::Single, G::Dialect, false),
        (
            "jsonContains",
            FilterValueInputKind::Single,
            G::Dialect,
            false,
        ),
    ];
    assert_eq!(expected.len(), 22, "React ships 22 operators");
    for (id, kind, group, escapes) in expected {
        let meta = filter_operator_meta(id).unwrap_or_else(|| panic!("{id} has a table row"));
        assert_eq!(meta.id, *id);
        assert_eq!(meta.value_input, *kind, "{id} value control");
        assert_eq!(meta.group, *group, "{id} group");
        assert_eq!(meta.escapes_like_pattern, *escapes, "{id} like flag");
        assert_eq!(meta.dialect, *group == G::Dialect, "{id} dialect flag");
        assert_eq!(value_input_for(id), *kind, "{id} value_input_for");
    }
    assert!(filter_operator_meta("notAnOperator").is_none());
    assert_eq!(
        value_input_for("notAnOperator"),
        FilterValueInputKind::Single,
        "unknown operators degrade to a single field, like React"
    );
}

#[test]
fn operators_for_column_is_the_type_and_driver_intersection_with_dialects_last() {
    let supported = ["eq", "like", "regex", "jsonContains", "between"];
    // text: eq, like (shared) then regex (dialect); jsonContains is JSON only;
    // `between` is not a text operator.
    assert_eq!(
        operators_for_column(Some("varchar(64)"), &supported, None),
        vec!["eq", "like", "regex"]
    );
    // number: only `eq` and `between` of the declared set; no like/regex.
    assert_eq!(
        operators_for_column(Some("int4"), &supported, None),
        vec!["eq", "between"]
    );
    // json: `eq` plus the json dialect; `like`/`regex` are not offered.
    assert_eq!(
        operators_for_column(Some("jsonb"), &supported, None),
        vec!["eq", "jsonContains"]
    );
    // an empty driver whitelist yields an empty intersection (the panel owns
    // the "empty means shared" rule, exactly as in React).
    assert!(operators_for_column(Some("varchar(64)"), &[], None).is_empty());
}

#[test]
fn normalize_operator_prefers_current_then_eq_then_first_then_keeps_current() {
    // current still allowed → unchanged.
    assert_eq!(
        normalize_operator_for_column("like", Some("varchar(64)"), &["eq", "like"], None),
        "like"
    );
    // current dropped, `eq` available → `eq`.
    assert_eq!(
        normalize_operator_for_column("like", Some("int4"), &["eq", "between"], None),
        "eq"
    );
    // neither current nor `eq` available → first of the allowed list.
    assert_eq!(
        normalize_operator_for_column("eq", Some("varchar(64)"), &["like", "contains"], None),
        "like"
    );
    // nothing allowed → keep the current operator instead of inventing one.
    assert_eq!(
        normalize_operator_for_column("like", Some("int4"), &["regex"], None),
        "like"
    );
}

#[test]
fn cell_types_for_operator_is_the_inverse_of_the_matrix() {
    let text_like = cell_types_for_operator("like");
    assert!(text_like.contains(&CellType::Text));
    assert!(text_like.contains(&CellType::Unknown));
    assert!(
        !text_like.contains(&CellType::Enum),
        "no LIKE on an enum column"
    );
    assert!(
        !text_like.contains(&CellType::Uuid),
        "no LIKE on a uuid column"
    );
    assert!(cell_types_for_operator("between").contains(&CellType::Number));
    assert!(!cell_types_for_operator("between").contains(&CellType::Text));
    assert_eq!(
        cell_types_for_operator("jsonContains"),
        vec![CellType::Json],
        "jsonContains is a JSON-only dialect operator"
    );
}

// ---------------------------------------------------------------------------
// 2. convertFilterValue — exact value conversions, including `none` collapse.
// ---------------------------------------------------------------------------

#[test]
fn convert_filter_value_keeps_the_value_when_kinds_match_or_one_side_is_none() {
    use FilterValueInputKind as K;
    let tokens = FilterValue::Tokens(vec!["a".into(), "b".into()]);
    assert_eq!(convert_filter_value(K::Tokens, K::Tokens, &tokens), tokens);
    // to `none`: kept so switching back restores the value.
    assert_eq!(
        convert_filter_value(K::Single, K::None, &FilterValue::Single("alice".into())),
        FilterValue::Single("alice".into())
    );
    // from `none`: kept, so switching from isNull to eq restores the value.
    assert_eq!(
        convert_filter_value(K::None, K::Single, &FilterValue::Single("alice".into())),
        FilterValue::Single("alice".into())
    );
}

#[test]
fn convert_filter_value_uses_the_exact_react_conversions() {
    use FilterValueInputKind as K;
    // single → pair: literal becomes the lower bound, upper empty.
    assert_eq!(
        convert_filter_value(K::Single, K::Pair, &FilterValue::Single("alice".into())),
        FilterValue::Pair("alice".into(), String::new())
    );
    // single → tokens: comma split + trim + drop empties.
    assert_eq!(
        convert_filter_value(K::Single, K::Tokens, &FilterValue::Single(" a, ,b ".into())),
        FilterValue::Tokens(vec!["a".into(), "b".into()])
    );
    // pair → single: lower bound only.
    assert_eq!(
        convert_filter_value(
            K::Pair,
            K::Single,
            &FilterValue::Pair("18".into(), "30".into())
        ),
        FilterValue::Single("18".into())
    );
    // pair → tokens: both bounds, empty ones filtered out.
    assert_eq!(
        convert_filter_value(
            K::Pair,
            K::Tokens,
            &FilterValue::Pair("18".into(), String::new())
        ),
        FilterValue::Tokens(vec!["18".into()])
    );
    // tokens → single: comma-joined with a space.
    assert_eq!(
        convert_filter_value(
            K::Tokens,
            K::Single,
            &FilterValue::Tokens(vec!["a".into(), "b".into()])
        ),
        FilterValue::Single("a, b".into())
    );
    // tokens → pair: first two tokens, missing upper empty.
    assert_eq!(
        convert_filter_value(K::Tokens, K::Pair, &FilterValue::Tokens(vec!["18".into()])),
        FilterValue::Pair("18".into(), String::new())
    );
}

#[test]
fn to_pair_and_to_tokens_match_the_react_shapes() {
    assert_eq!(
        to_pair(&FilterValue::Single("a, b".into())),
        ("a".into(), "b".into())
    );
    assert_eq!(
        to_pair(&FilterValue::Single("x".into())),
        ("x".into(), String::new())
    );
    assert_eq!(
        to_pair(&FilterValue::Tokens(vec!["a".into(), "b".into()])),
        ("a".into(), "b".into())
    );
    assert_eq!(
        to_tokens(&FilterValue::Pair("lo".into(), "hi".into())),
        vec!["lo".to_string(), "hi".to_string()]
    );
    assert_eq!(to_tokens(&FilterValue::None), Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// 3. isCompleteFilter — ported from stores/tableData/filterUtils.ts.
// ---------------------------------------------------------------------------

#[test]
fn is_complete_filter_matches_the_react_predicate() {
    let cond = |op, value| FilterCondition::new("name", op, value);
    // no column is never complete.
    assert!(!is_complete_filter(&FilterCondition::new(
        "",
        "eq",
        FilterValue::Single("a".into())
    )));
    // value-less operators are complete on their own.
    assert!(is_complete_filter(&cond("isNull", FilterValue::None)));
    // single: only the empty string is missing (React does not trim here).
    assert!(!is_complete_filter(&cond(
        "eq",
        FilterValue::Single(String::new())
    )));
    assert!(is_complete_filter(&cond(
        "eq",
        FilterValue::Single(" ".into())
    )));
    assert!(!is_complete_filter(&cond("eq", FilterValue::None)));
    // pair: exactly two filled bounds.
    assert!(is_complete_filter(&cond(
        "between",
        FilterValue::Pair("1".into(), "2".into())
    )));
    assert!(!is_complete_filter(&cond(
        "between",
        FilterValue::Pair("1".into(), String::new())
    )));
    assert!(is_complete_filter(&cond(
        "between",
        FilterValue::Single("1,2".into())
    )));
    assert!(!is_complete_filter(&cond(
        "between",
        FilterValue::Single("1".into())
    )));
    // tokens: at least one non-empty value.
    assert!(!is_complete_filter(&cond(
        "in",
        FilterValue::Tokens(vec![])
    )));
    assert!(is_complete_filter(&cond(
        "in",
        FilterValue::Tokens(vec!["a".into()])
    )));
    assert!(is_complete_filter(&cond(
        "in",
        FilterValue::Single("a,,b".into())
    )));
    assert!(!is_complete_filter(&cond(
        "in",
        FilterValue::Single(String::new())
    )));
}

// ---------------------------------------------------------------------------
// 4. i18n: every key the editor resolves must exist in the React-derived table.
// ---------------------------------------------------------------------------

#[test]
fn every_i18n_key_used_by_the_editor_exists() {
    let operators = [
        "eq",
        "ne",
        "gt",
        "lt",
        "gte",
        "lte",
        "between",
        "notBetween",
        "like",
        "contains",
        "notContains",
        "startsWith",
        "endsWith",
        "in",
        "notIn",
        "isNull",
        "isNotNull",
        "isEmpty",
        "isNotEmpty",
        "regex",
        "notRegex",
        "jsonContains",
    ];
    for op in operators {
        let key = format!("filter.{op}");
        assert!(has(&key), "missing i18n key {key}");
    }
    for key in [
        "filter.value",
        "filter.tokensPlaceholder",
        "filter.and",
        "filter.betweenInverted",
        "filter.likeCaseInsensitiveHint",
        "filter.tokenRemove",
        "filter.remove",
    ] {
        assert!(has(key), "missing i18n key {key}");
    }
}
