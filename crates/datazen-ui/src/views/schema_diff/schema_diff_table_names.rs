use datazen_ui_api::native_transfer::TransferCatalog;
use std::collections::HashMap;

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

fn qualified_name(name: &str, schema: Option<&str>) -> String {
    schema.map_or_else(|| name.to_owned(), |schema| format!("{schema}.{name}"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_transfer_state::NativeTransferState;
    use datazen_ui_api::native_transfer::{NativeSqlScope, TransferChoice};
    use TablePickOriginVm::{Both, SourceOnly, TargetOnly};

    fn catalog(id: &str, schema: Option<&str>, names: &[&str]) -> TransferCatalog {
        TransferCatalog {
            scope_databases: Vec::new(),
            scope_schemas: Vec::new(),
            choice: TransferChoice {
                requested_scope: None,
                connection_id: id.to_owned(),
                table: None,
            },
            tables: names.iter().map(|name| (*name).to_owned()).collect(),
            columns: Vec::new(),
            column_types: Vec::new(),
            primary_keys: Vec::new(),
            identity: id.to_owned(),
            read_only: true,
            sql_scope: schema.map(|schema| NativeSqlScope {
                engine: "postgresql".into(),
                database: id.into(),
                schema: Some(schema.into()),
            }),
        }
    }

    fn expected(
        source: Option<String>,
        target: Option<String>,
        origin: TablePickOriginVm,
    ) -> SchemaDiffTablePickVm {
        SchemaDiffTablePickVm {
            name: source.as_ref().or(target.as_ref()).unwrap().clone(),
            enabled: origin != TargetOnly,
            origin,
            source_name: source,
            target_name: target,
        }
    }

    #[test]
    fn scoped_catalog_projection_ignores_empty_names_and_preserves_dotted_tables() {
        let source = catalog("source", Some("public"), &["orders", "", "qa.a", "global"]);
        let target = catalog("target", None, &[]);
        assert_eq!(
            merge_catalog_table_picks(&source, &target)
                .iter()
                .map(|pick| pick.name.as_str())
                .collect::<Vec<_>>(),
            ["public.global", "public.orders", "public.qa.a"]
        );
        use datazen_ui_api::native_schema_config::catalog_table;
        assert_eq!(catalog_table(&source, "public.qa.a"), Some("qa.a"));
        assert_eq!(catalog_table(&source, "foreign.orders"), None);
    }

    #[test]
    fn qualification_follows_the_delivered_catalog() {
        for (schema, display) in [
            (Some("public"), "public.orders"),
            (Some("sales"), "sales.orders"),
            (None, "orders"),
            (Some("  public  "), "public.orders"),
            (Some("   "), "orders"),
        ] {
            assert_eq!(
                merge_catalog_table_picks(
                    &catalog("source", schema, &["orders"]),
                    &catalog("target", None, &[])
                ),
                [expected(Some(display.to_owned()), None, SourceOnly)]
            );
        }
    }

    #[test]
    fn borrowed_scoped_catalog_preserves_the_legacy_qualified_projection() {
        let pairs = [
            ("a", Both),
            ("qa.a", SourceOnly),
            ("Z", Both),
            ("z", Both),
            ("Å", SourceOnly),
            ("å", SourceOnly),
            ("dup", SourceOnly),
            ("s.dup", TargetOnly),
            ("target_only", TargetOnly),
        ];
        for (source_schema, target_schema, source_prefix, target_prefix, order) in [
            (
                Some("public"),
                Some("dest"),
                "public.",
                "dest.",
                [7, 8, 0, 6, 1, 2, 3, 4, 5],
            ),
            (
                Some(" qa "),
                Some("dest"),
                "qa.",
                "dest.",
                [7, 8, 0, 6, 1, 2, 3, 4, 5],
            ),
            (Some("s"), None, "s.", "", [0, 6, 7, 1, 2, 3, 4, 5, 8]),
            (None, None, "", "", [0, 6, 1, 7, 8, 2, 3, 4, 5]),
            (
                Some("   "),
                Some("dotted.schema"),
                "",
                "dotted.schema.",
                [0, 7, 8, 6, 1, 2, 3, 4, 5],
            ),
        ] {
            let source = catalog(
                "source",
                source_schema,
                &["a", "qa.a", "Z", "z", "Å", "å", "", "dup", "dup"],
            );
            let target = catalog(
                "target",
                target_schema,
                &["a", "s.dup", "Z", "z", "target_only"],
            );
            let golden = order
                .into_iter()
                .map(|i| {
                    let (raw, origin) = pairs[i];
                    expected(
                        (origin != TargetOnly).then(|| format!("{source_prefix}{raw}")),
                        (origin != SourceOnly).then(|| format!("{target_prefix}{raw}")),
                        origin,
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(merge_catalog_table_picks(&source, &target), golden);
        }
        let source = catalog("source", Some("s"), &["Z", "z", "dup"]);
        let target = catalog("target", None, &["s.dup", "Z", "z"]);
        let picks = merge_catalog_table_picks(&source, &target);
        assert_eq!(
            picks
                .iter()
                .map(|pick| pick.name.as_str())
                .collect::<Vec<_>>(),
            ["s.dup", "s.dup", "s.Z", "s.z"]
        );
        assert_eq!((picks[0].origin, picks[1].origin), (SourceOnly, TargetOnly));
        assert!(picks[0].enabled);
        assert!(!picks[1].enabled);
    }

    #[test]
    fn pairing_rules_merge_both_delivered_catalogs() {
        let source = catalog("source", Some("public"), &["orders", "users"]);
        let target = catalog("target", Some("reports"), &["orders", "report_lines"]);
        assert_eq!(
            merge_catalog_table_picks(&source, &target),
            [
                expected(
                    Some("public.orders".into()),
                    Some("reports.orders".into()),
                    Both
                ),
                expected(Some("public.users".into()), None, SourceOnly),
                expected(None, Some("reports.report_lines".into()), TargetOnly)
            ]
        );
    }

    #[test]
    fn picks_sort_locale_like_and_duplicates_keep_the_last_row() {
        let source = catalog("source", Some("s"), &["Zebra", "apple", "dup", "dup"]);
        let target = catalog("target", None, &["BAZ"]);
        let picks = merge_catalog_table_picks(&source, &target);
        assert_eq!(
            picks
                .iter()
                .map(|pick| pick.name.as_str())
                .collect::<Vec<_>>(),
            ["BAZ", "s.apple", "s.dup", "s.Zebra"]
        );
        assert_eq!(picks[2], expected(Some("s.dup".into()), None, SourceOnly));
        let internal = merge_picks(
            [("dup", Some("a")), ("dup", Some("b"))].into_iter(),
            std::iter::empty(),
        );
        assert_eq!(internal, [expected(Some("b.dup".into()), None, SourceOnly)]);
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
        assert!(diff().is_identical());
        let mut target_only = diff();
        target_only.target_only = Some(true);
        assert!(!target_only.is_identical());
        let mut missing = diff();
        missing.added = vec![ColumnDiffVm::new("email", "text", true, false)];
        assert!(!missing.is_identical());
        let mut missing_explicit = diff();
        missing_explicit.missing_on_target =
            Some(vec![ColumnDiffVm::new("email", "text", true, false)]);
        assert!(!missing_explicit.is_identical());
        let mut extra = diff();
        extra.removed = vec![ColumnDiffVm::new("old", "text", true, false)];
        assert!(!extra.is_identical());
        let mut changed = diff();
        changed.changed = vec![
            crate::components::schema::schema_diff_panel::ChangedColumnDiffVm {
                name: "email".to_owned(),
                ..Default::default()
            },
        ];
        assert!(!changed.is_identical());
        let mut checks = diff();
        checks.missing_check_constraints = Some(vec![CheckConstraintDiffVm {
            name: "c".to_owned(),
            expression: "x > 0".to_owned(),
        }]);
        assert!(!checks.is_identical());
        let mut extra_checks = diff();
        extra_checks.extra_check_constraints = Some(Vec::new());
        assert!(extra_checks.is_identical(), "empty list is no change");
        let mut options = diff();
        options.table_options = Some(TableOptionsDiffVm::default());
        assert!(!options.is_identical());
    }

    #[test]
    fn enabled_selectors_split_by_exact_catalog_origin() {
        let mut state = NativeTransferState::default();
        state.source.catalog = Some(catalog("source", Some("s"), &["alpha", "beta", "gamma"]));
        state.target.catalog = Some(catalog("target", Some("t"), &["alpha", "beta", "archive"]));
        assert!(state
            .restore_schema_tables(&["s.alpha".into(), "s.gamma".into()], &["t.archive".into()]));
        assert_eq!(
            state.schema_table_config_names(),
            (
                vec!["s.alpha".to_owned(), "s.gamma".to_owned()],
                vec!["t.archive".to_owned()]
            )
        );
        let selected = state.selected_schema_tables();
        assert_eq!(
            selected
                .iter()
                .map(|pick| (
                    pick.source_name.as_deref(),
                    pick.target_name.as_deref(),
                    pick.origin
                ))
                .collect::<Vec<_>>(),
            [
                (Some("alpha"), Some("alpha"), Both),
                (Some("gamma"), None, SourceOnly),
                (None, Some("archive"), TargetOnly)
            ]
        );
        state.target.catalog = Some(catalog("target", None, &["bare"]));
        assert!(state.restore_schema_tables(&[], &["bare".into()]));
        assert_eq!(
            state.schema_table_config_names(),
            (Vec::<String>::new(), vec!["bare".to_owned()])
        );
        assert!(!state.restore_schema_tables(&["s.missing".into()], &["bare".into()]));
        assert!(state.selected_schema_tables().is_empty());
    }
}
