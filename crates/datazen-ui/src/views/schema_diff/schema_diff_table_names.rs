
#![allow(dead_code)]

use datazen_ui_api::native_transfer::TransferCatalog;
use std::collections::HashMap;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TableTypeVm {
        Table => "table",
        View => "view",
        MaterializedView => "materializedView",
        SystemTable => "systemTable",
    }
    pub fn wire_str;
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableInfoVm {
    pub name: String,
    pub schema: Option<String>,
    pub table_type: TableTypeVm,
    pub row_count: Option<u64>,
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TablePickOriginVm {
        Both => "both",
        SourceOnly => "source-only",
        TargetOnly => "target-only",
    }
    pub fn wire_str;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchemaDiffTablePickVm {
    pub name: String,
    pub enabled: bool,
    pub origin: TablePickOriginVm,
    pub source_name: Option<String>,
    pub target_name: Option<String>,
}

fn trimmed_schema(schema: Option<&str>) -> Option<&str> {
    schema.map(str::trim).filter(|value| !value.is_empty())
}

pub fn filter_tables_for_schema<'a>(
    tables: &'a [TableInfoVm],
    active_schema: &str,
) -> Vec<&'a TableInfoVm> {
    tables
        .iter()
        .filter(|table| {
            table.table_type == TableTypeVm::Table
                && !table.name.is_empty()
                && trimmed_schema(table.schema.as_deref())
                    .is_none_or(|schema| active_schema.is_empty() || schema == active_schema)
        })
        .collect()
}

fn qualified_name(name: &str, schema: Option<&str>) -> String {
    schema.map_or_else(|| name.to_owned(), |schema| format!("{schema}.{name}"))
}

pub fn qualify_schema_diff_table_name(table: &TableInfoVm, active_schema: &str) -> String {
    qualified_name(
        &table.name,
        trimmed_schema(table.schema.as_deref())
            .filter(|schema| active_schema.is_empty() || *schema == active_schema),
    )
}

pub fn merge_schema_diff_table_picks(
    source_tables: &[TableInfoVm],
    target_tables: &[TableInfoVm],
    source_schema: &str,
    target_schema: &str,
) -> Vec<SchemaDiffTablePickVm> {
    fn names(table: &TableInfoVm) -> (&str, Option<&str>) {
        (table.name.as_str(), trimmed_schema(table.schema.as_deref()))
    }
    merge_picks(
        filter_tables_for_schema(source_tables, source_schema)
            .into_iter()
            .map(names),
        filter_tables_for_schema(target_tables, target_schema)
            .into_iter()
            .map(names),
    )
}

fn catalog_names(catalog: &TransferCatalog) -> impl Iterator<Item = (&str, Option<&str>)> {
    let schema = trimmed_schema(
        catalog
            .sql_scope
            .as_ref()
            .and_then(|scope| scope.schema.as_deref()),
    );
    catalog
        .tables
        .iter()
        .filter(|name| !name.is_empty())
        .map(move |name| (name.as_str(), schema))
}

pub(crate) fn merge_catalog_table_picks(
    source: &TransferCatalog,
    target: &TransferCatalog,
) -> Vec<SchemaDiffTablePickVm> {
    merge_picks(catalog_names(source), catalog_names(target))
}

fn merge_picks<'a>(
    source: impl Iterator<Item = (&'a str, Option<&'a str>)>,
    target: impl Iterator<Item = (&'a str, Option<&'a str>)>,
) -> Vec<SchemaDiffTablePickVm> {
    let mut indices = HashMap::new();
    let mut rows = Vec::new();
    for (side, row) in source.map(|row| (0, row)).chain(target.map(|row| (1, row))) {
        let index = *indices.entry(row.0).or_insert_with(|| {
            let index = rows.len();
            rows.push([None, None]);
            index
        });
        rows[index][side] = Some(row);
    }
    let mut picks: Vec<_> = rows
        .into_iter()
        .map(|[source, target]| {
            let name = |(raw, schema)| qualified_name(raw, schema);
            let source_name = source.map(name);
            let target_name = target.map(name);
            let origin = match (&source_name, &target_name) {
                (Some(_), Some(_)) => TablePickOriginVm::Both,
                (Some(_), None) => TablePickOriginVm::SourceOnly,
                (None, _) => TablePickOriginVm::TargetOnly,
            };
            SchemaDiffTablePickVm {
                name: source_name
                    .as_ref()
                    .or(target_name.as_ref())
                    .cloned()
                    .unwrap_or_default(),
                enabled: origin != TablePickOriginVm::TargetOnly,
                origin,
                source_name,
                target_name,
            }
        })
        .collect();
    picks.sort_by_cached_key(|pick| pick.name.to_lowercase());
    picks
}

pub fn table_diff_has_changes(
    diff: &crate::components::schema::schema_diff_panel::TableSchemaDiffVm,
) -> bool {
    !diff.is_identical()
}

pub fn enabled_table_names(picks: &[SchemaDiffTablePickVm]) -> Vec<String> {
    picks
        .iter()
        .filter(|row| row.enabled)
        .map(|row| row.name.clone())
        .collect()
}

pub fn enabled_source_table_names(picks: &[SchemaDiffTablePickVm]) -> Vec<String> {
    picks
        .iter()
        .filter(|row| row.enabled && row.origin != TablePickOriginVm::TargetOnly)
        .map(|row| row.source_name.clone().unwrap_or_else(|| row.name.clone()))
        .collect()
}

pub fn enabled_target_only_table_names(picks: &[SchemaDiffTablePickVm]) -> Vec<String> {
    picks
        .iter()
        .filter(|row| row.enabled && row.origin == TablePickOriginVm::TargetOnly)
        .map(|row| row.target_name.clone().unwrap_or_else(|| row.name.clone()))
        .collect()
}

pub mod tests {
    use super::*;

    fn table(schema: Option<&str>, name: &str) -> TableInfoVm {
        TableInfoVm {
            name: name.to_owned(),
            schema: schema.map(str::to_owned),
            table_type: TableTypeVm::Table,
            row_count: None,
        }
    }

    fn relation(kind: TableTypeVm, schema: Option<&str>, name: &str) -> TableInfoVm {
        TableInfoVm {
            table_type: kind,
            ..table(schema, name)
        }
    }

    #[test]
    fn schema_filter_keeps_tables_of_the_active_schema() {
        let tables = vec![
            table(Some("public"), "orders"),
            relation(TableTypeVm::MaterializedView, Some("public"), "mv"),
            relation(TableTypeVm::SystemTable, Some("public"), "sys"),
            table(Some("sales"), "deals"),
            table(None, "global"),
            relation(TableTypeVm::Table, Some("public"), ""),
        ];
        let names = |active: &str| {
            filter_tables_for_schema(&tables, active)
                .iter()
                .map(|table| table.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("public"), vec!["orders", "global"]);
        assert_eq!(names("sales"), vec!["deals", "global"]);
        assert_eq!(names(""), vec!["orders", "deals", "global"]);
    }

    #[test]
    fn qualification_follows_the_active_schema() {
        assert_eq!(
            qualify_schema_diff_table_name(&table(Some("public"), "orders"), "public"),
            "public.orders"
        );
        assert_eq!(
            qualify_schema_diff_table_name(&table(Some("public"), "orders"), ""),
            "public.orders"
        );
        assert_eq!(
            qualify_schema_diff_table_name(&table(Some("sales"), "deals"), "public"),
            "deals"
        );
        assert_eq!(
            qualify_schema_diff_table_name(&table(None, "orders"), "public"),
            "orders"
        );
        assert_eq!(
            qualify_schema_diff_table_name(&table(Some("  public  "), "orders"), "public"),
            "public.orders"
        );
        assert_eq!(
            qualify_schema_diff_table_name(&table(Some("   "), "orders"), ""),
            "orders"
        );
    }

    #[test]
    fn borrowed_scoped_catalog_preserves_the_legacy_qualified_projection() {
        use datazen_ui_api::native_transfer::{NativeSqlScope, TransferChoice};

        let catalog = |schema: Option<&str>, names: &[&str]| TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice: TransferChoice {
                requested_scope: None,
                connection_id: String::new(),
                table: None,
            },
            tables: names.iter().map(|name| (*name).to_owned()).collect(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            identity: "fixture".to_owned(),
            read_only: true,
            sql_scope: schema.map(|schema| NativeSqlScope {
                engine: String::new(),
                database: "fixture".to_owned(),
                schema: Some(schema.to_owned()),
            }),
        };
        let legacy_inventory = |catalog: &TransferCatalog| {
            catalog
                .tables
                .iter()
                .map(|name| {
                    table(
                        catalog
                            .sql_scope
                            .as_ref()
                            .and_then(|scope| scope.schema.as_deref()),
                        name,
                    )
                })
                .collect::<Vec<_>>()
        };
        for (source_schema, target_schema) in [
            (Some("public"), Some("dest")),
            (Some(" qa "), Some("dest")),
            (Some("s"), None),
            (None, None),
            (Some("   "), Some("dotted.schema")),
        ] {
            let source = catalog(
                source_schema,
                &["a", "qa.a", "Z", "z", "Å", "å", "", "dup", "dup"],
            );
            let target = catalog(target_schema, &["a", "s.dup", "Z", "z", "target_only"]);
            let expected = merge_schema_diff_table_picks(
                &legacy_inventory(&source),
                &legacy_inventory(&target),
                "",
                "",
            );
            assert_eq!(merge_catalog_table_picks(&source, &target), expected);
        }

        let source = catalog(Some("s"), &["Z", "z", "dup"]);
        let target = catalog(None, &["s.dup", "Z", "z"]);
        let picks = merge_catalog_table_picks(&source, &target);
        assert_eq!(
            picks
                .iter()
                .map(|pick| pick.name.as_str())
                .collect::<Vec<_>>(),
            ["s.dup", "s.dup", "s.Z", "s.z"]
        );
        assert_eq!(picks[0].origin, TablePickOriginVm::SourceOnly);
        assert_eq!(picks[1].origin, TablePickOriginVm::TargetOnly);
        assert!(picks[0].enabled);
        assert!(!picks[1].enabled);
    }

    #[test]
    fn pairing_rules_merge_both_sides() {
        let picks = merge_schema_diff_table_picks(
            &[
                table(Some("public"), "orders"),
                table(Some("public"), "users"),
            ],
            &[
                table(None, "orders"),
                table(Some("reports"), "report_lines"),
            ],
            "public",
            "",
        );
        assert_eq!(
            picks,
            vec![
                SchemaDiffTablePickVm {
                    name: "public.orders".to_owned(),
                    enabled: true,
                    origin: TablePickOriginVm::Both,
                    source_name: Some("public.orders".to_owned()),
                    target_name: Some("orders".to_owned()),
                },
                SchemaDiffTablePickVm {
                    name: "public.users".to_owned(),
                    enabled: true,
                    origin: TablePickOriginVm::SourceOnly,
                    source_name: Some("public.users".to_owned()),
                    target_name: None,
                },
                SchemaDiffTablePickVm {
                    name: "reports.report_lines".to_owned(),
                    enabled: false,
                    origin: TablePickOriginVm::TargetOnly,
                    source_name: None,
                    target_name: Some("reports.report_lines".to_owned()),
                },
            ]
        );
    }

    #[test]
    fn picks_sort_locale_like_and_duplicates_keep_the_last_row() {
        let source = vec![
            table(Some("s"), "Zebra"),
            table(None, "apple"),
            table(Some("a"), "dup"),
            table(Some("b"), "dup"),
        ];
        let target = vec![table(None, "BAZ")];
        let picks = merge_schema_diff_table_picks(&source, &target, "", "");
        let names: Vec<&str> = picks.iter().map(|pick| pick.name.as_str()).collect();
        assert_eq!(names, vec!["apple", "b.dup", "BAZ", "s.Zebra"]);
        let dup = &picks[1];
        assert_eq!(dup.source_name.as_deref(), Some("b.dup"));
        assert_eq!(dup.origin, TablePickOriginVm::SourceOnly);
        assert!(dup.enabled);

        let picks = merge_schema_diff_table_picks(
            &[table(Some("s"), "dup")],
            &[table(None, "s.dup")],
            "",
            "",
        );
        assert_eq!(picks[0].origin, TablePickOriginVm::SourceOnly);
        assert_eq!(picks[1].origin, TablePickOriginVm::TargetOnly);
        assert_eq!(picks[0].name, "s.dup");
        assert_eq!(picks[1].name, "s.dup");
    }


    use crate::components::schema::schema_diff_panel::{
        CheckConstraintDiffVm, ColumnDiffVm, TableOptionsDiffVm, TableSchemaDiffVm,
    };

    fn diff() -> TableSchemaDiffVm {
        TableSchemaDiffVm {
            table: "users".to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn has_changes_detects_every_delta_kind() {
        assert!(!table_diff_has_changes(&diff()));
        let mut target_only = diff();
        target_only.target_only = Some(true);
        assert!(table_diff_has_changes(&target_only));
        let mut missing = diff();
        missing.added = vec![ColumnDiffVm::new("email", "text", true, false)];
        assert!(table_diff_has_changes(&missing));
        let mut missing_explicit = diff();
        missing_explicit.missing_on_target =
            Some(vec![ColumnDiffVm::new("email", "text", true, false)]);
        assert!(table_diff_has_changes(&missing_explicit));
        let mut extra = diff();
        extra.removed = vec![ColumnDiffVm::new("old", "text", true, false)];
        assert!(table_diff_has_changes(&extra));
        let mut changed = diff();
        changed.changed = vec![
            crate::components::schema::schema_diff_panel::ChangedColumnDiffVm {
                name: "email".to_owned(),
                ..Default::default()
            },
        ];
        assert!(table_diff_has_changes(&changed));
        let mut checks = diff();
        checks.missing_check_constraints = Some(vec![CheckConstraintDiffVm {
            name: "c".to_owned(),
            expression: "x > 0".to_owned(),
        }]);
        assert!(table_diff_has_changes(&checks));
        let mut extra_checks = diff();
        extra_checks.extra_check_constraints = Some(Vec::new());
        assert!(
            !table_diff_has_changes(&extra_checks),
            "empty list is no change"
        );
        let mut options = diff();
        options.table_options = Some(TableOptionsDiffVm::default());
        assert!(table_diff_has_changes(&options));
    }

    #[test]
    fn enabled_selectors_split_by_origin() {
        let picks = vec![
            SchemaDiffTablePickVm {
                name: "alpha".to_owned(),
                enabled: true,
                origin: TablePickOriginVm::Both,
                source_name: Some("s.alpha".to_owned()),
                target_name: Some("t.alpha".to_owned()),
            },
            SchemaDiffTablePickVm {
                name: "beta".to_owned(),
                enabled: false,
                origin: TablePickOriginVm::Both,
                source_name: Some("s.beta".to_owned()),
                target_name: Some("t.beta".to_owned()),
            },
            SchemaDiffTablePickVm {
                name: "gamma".to_owned(),
                enabled: true,
                origin: TablePickOriginVm::SourceOnly,
                source_name: Some("s.gamma".to_owned()),
                target_name: None,
            },
            SchemaDiffTablePickVm {
                name: "archive".to_owned(),
                enabled: true,
                origin: TablePickOriginVm::TargetOnly,
                source_name: None,
                target_name: Some("t.archive".to_owned()),
            },
        ];
        assert_eq!(enabled_table_names(&picks), ["alpha", "gamma", "archive"]);
        assert_eq!(enabled_source_table_names(&picks), ["s.alpha", "s.gamma"]);
        assert_eq!(enabled_target_only_table_names(&picks), ["t.archive"]);
        let bare = vec![SchemaDiffTablePickVm {
            name: "bare".to_owned(),
            enabled: true,
            origin: TablePickOriginVm::TargetOnly,
            source_name: None,
            target_name: None,
        }];
        assert_eq!(enabled_target_only_table_names(&bare), ["bare"]);
    }
}
