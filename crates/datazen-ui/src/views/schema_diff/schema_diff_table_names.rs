
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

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

fn trimmed_schema(schema: &Option<String>) -> Option<&str> {
    schema
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn filter_tables_for_schema<'a>(
    tables: &'a [TableInfoVm],
    active_schema: &str,
) -> Vec<&'a TableInfoVm> {
    tables
        .iter()
        .filter(|table| {
            if table.table_type != TableTypeVm::Table || table.name.is_empty() {
                return false;
            }
            match trimmed_schema(&table.schema) {
                None => true,
                Some(schema) if !active_schema.is_empty() => schema == active_schema,
                Some(_) => true,
            }
        })
        .collect()
}

pub fn qualify_schema_diff_table_name(table: &TableInfoVm, active_schema: &str) -> String {
    if let Some(schema) = trimmed_schema(&table.schema) {
        if active_schema.is_empty() || schema == active_schema {
            return format!("{schema}.{}", table.name);
        }
    }
    table.name.clone()
}

pub fn merge_schema_diff_table_picks(
    source_tables: &[TableInfoVm],
    target_tables: &[TableInfoVm],
    source_schema: &str,
    target_schema: &str,
) -> Vec<SchemaDiffTablePickVm> {
    let source = filter_tables_for_schema(source_tables, source_schema);
    let target = filter_tables_for_schema(target_tables, target_schema);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut relations: Vec<&str> = Vec::new();
    let mut source_by_relation: HashMap<&str, &TableInfoVm> = HashMap::new();
    for table in &source {
        source_by_relation.insert(table.name.as_str(), table);
        if seen.insert(table.name.as_str()) {
            relations.push(table.name.as_str());
        }
    }
    let mut target_by_relation: HashMap<&str, &TableInfoVm> = HashMap::new();
    for table in &target {
        target_by_relation.insert(table.name.as_str(), table);
        if seen.insert(table.name.as_str()) {
            relations.push(table.name.as_str());
        }
    }
    let mut picks: Vec<SchemaDiffTablePickVm> = relations
        .into_iter()
        .map(|relation| {
            let source_table = source_by_relation.get(relation).copied();
            let target_table = target_by_relation.get(relation).copied();
            let source_name =
                source_table.map(|table| qualify_schema_diff_table_name(table, source_schema));
            let target_name =
                target_table.map(|table| qualify_schema_diff_table_name(table, target_schema));
            let origin = match (source_table, target_table) {
                (Some(_), Some(_)) => TablePickOriginVm::Both,
                (Some(_), None) => TablePickOriginVm::SourceOnly,
                (None, _) => TablePickOriginVm::TargetOnly,
            };
            SchemaDiffTablePickVm {
                name: source_name
                    .clone()
                    .or(target_name.clone())
                    .unwrap_or_else(|| relation.to_owned()),
                enabled: origin != TablePickOriginVm::TargetOnly,
                origin,
                source_name,
                target_name,
            }
        })
        .collect();
    picks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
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
