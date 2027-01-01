use super::*;
use datazen_ui_api::{DatabaseNode, SchemaNode};

// Exact previous ranking pipeline, kept only as an independent comparison.
fn full_sort<T>(
    entries: impl Iterator<Item = T>,
    policy: Option<(NativeEditorCompletionQuotePolicy, &SqlCompletionDialect)>,
    label: impl Fn(&T, &dyn Fn(&str) -> String) -> String,
) -> Vec<String> {
    use NativeEditorCompletionQuotePolicy::{Always, Unquoted};
    let fallback = BaseTableSqlGenerator::new("\"");
    let mut items = Vec::new();
    for entry in entries {
        let Some((policy, dialect)) = policy else {
            items.push(label(&entry, &|name| fallback.quote(name)));
            continue;
        };
        if policy != Always {
            items.push(label(&entry, &|name| {
                if dialect.should_quote_identifier(name) {
                    dialect.quote_identifier(name)
                } else {
                    name.to_owned()
                }
            }));
        }
        if policy != Unquoted {
            items.push(label(&entry, &|name| dialect.quote_identifier(name)));
        }
    }
    items.sort_unstable();
    items.dedup();
    items.truncate(COMPLETION_LIMIT);
    items
}

fn names(count: usize) -> Vec<String> {
    let special = [
        "select",
        "two words",
        "Q\"uote",
        "literal.dot",
        "中文",
        "APP",
        "",
        "a",
    ];
    (0..count)
        .map(|i| {
            if i % 4 == 0 {
                special[(i / 4) % special.len()].to_owned()
            } else {
                format!("table_{:05}", (i * 17) % (count / 2 + 1))
            }
        })
        .collect()
}

#[test]
fn bounded_catalog_rank_matches_old_full_sort_for_relations_and_aliases() {
    use NativeEditorCompletionQuotePolicy::{Always, Both, Unquoted};
    let dialect = SqlCompletionDialect::catalog();
    let relation_label = |(schema, table): &(&str, &str), quote: &dyn Fn(&str) -> String| {
        if schema.is_empty() {
            quote(table)
        } else {
            format!("{}.{}", quote(schema), quote(table))
        }
    };
    for count in [0, 1, 4, 8, 9, 16, 17, 200, 5000] {
        let mut values = names(count);
        for reverse in [false, true] {
            if reverse {
                values.reverse();
            }
            let catalog = Catalog {
                databases: vec![
                    DatabaseNode {
                        name: "elsewhere".into(),
                        schemas: vec![SchemaNode {
                            name: "".into(),
                            tables: vec!["outside_scope".into()],
                            views: Vec::new(),
                        }],
                    },
                    DatabaseNode {
                        name: "current".into(),
                        schemas: vec![
                            SchemaNode {
                                name: "".into(),
                                tables: values.clone(),
                                views: values.iter().rev().take(12).cloned().collect(),
                            },
                            SchemaNode {
                                name: "schema.dot\"中文".into(),
                                tables: values.iter().rev().take(200).cloned().collect(),
                                views: vec!["select".into()],
                            },
                        ],
                    },
                ],
            };
            for prefix in ["", "TaBlE_", "sel", "absent"] {
                for policy in [
                    None,
                    Some((Always, &dialect)),
                    Some((Both, &dialect)),
                    Some((Unquoted, &dialect)),
                ] {
                    let rows = catalog.databases[1].schemas.iter().flat_map(|schema| {
                        schema
                            .tables
                            .iter()
                            .chain(&schema.views)
                            .filter(move |name| starts_with_ignore_ascii_case(name, prefix))
                            .map(|name| (schema.name.as_str(), name.as_str()))
                    });
                    let expected = full_sort(rows, policy, relation_label);
                    assert_eq!(
                        relations_with_policy(&catalog, "current", prefix, policy),
                        expected,
                        "count={count} reverse={reverse} prefix={prefix}"
                    );
                    // The exact literal alias/table prefix belongs to the
                    // caller; only the column name is quoted by this layer.
                    let filtered = || {
                        values.iter().filter(|name| {
                            !name.is_empty() && starts_with_ignore_ascii_case(name, prefix)
                        })
                    };
                    let label = |name: &&String, quote: &dyn Fn(&str) -> String| {
                        format!("a.{}", quote(name))
                    };
                    assert_eq!(
                        catalog_items(filtered(), policy, label),
                        full_sort(filtered(), policy, label)
                    );
                }
            }
        }
    }
}

#[test]
fn huge_ranking_never_retains_more_than_two_result_batches() {
    let values = names(5000);
    let mut ranked = Vec::new();
    for label in values.iter().rev() {
        push_catalog_item(&mut ranked, label.clone());
        assert!(ranked.len() <= 2 * COMPLETION_LIMIT);
    }
    rank_and_limit(&mut ranked);
    let mut expected = values;
    expected.sort_unstable();
    expected.dedup();
    expected.truncate(COMPLETION_LIMIT);
    assert_eq!(ranked, expected);
}
