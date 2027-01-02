use super::*;
use datazen_ui::views::navigator::build_flat_rows::deps::locator::MatchReason;

#[test]
fn raw_empty_groups_keep_duplicates_but_search_keeps_the_first_raw_id() {
    let mut params = base_params();
    let first = ConnectionSnapshot::new("same:id", "first-raw", "mysql");
    let mut repeated = ConnectionSnapshot::new("same:id", "later-alias", "mysql");
    repeated.pinned = Some(true);
    let mut other = ConnectionSnapshot::new("peer", "peer-name", "mysql");
    other.pinned = Some(true);
    params.grouped = vec![
        GroupedSection {
            group: "z".to_owned(),
            connections: vec![first],
        },
        GroupedSection {
            group: "__pinned__".to_owned(),
            connections: vec![repeated, other],
        },
    ];
    params.expanded_groups = HashSet::from(["z".to_owned(), "__pinned__".to_owned()]);
    let mut connections = |query: &str| {
        params.query = query.to_owned();
        rows_of(&params)
            .into_iter()
            .filter_map(|row| {
                let key = navigator_row_key(&row);
                match row {
                    NavigatorRow::Connection { id, name, section_group, match_payload, .. } => {
                        Some((id, name, section_group, key, match_payload))
                    }
                    _ => None,
                }
            })
            .collect::<Vec<_>>()
    };
    let empty = connections("");
    assert_eq!(empty.iter().map(|row| (row.0.as_str(), row.1.as_str(), row.2.as_str(), row.3.as_str())).collect::<Vec<_>>(),
        vec![
            ("same:id", "first-raw", "z", "conn:z:same:id"),
            ("same:id", "later-alias", "__pinned__", "conn:__pinned__:same:id"),
            ("peer", "peer-name", "__pinned__", "conn:__pinned__:peer"),
        ]);
    assert!(empty.iter().all(|row| row.4.is_none()));
    let whitespace = connections(" \t ");
    assert_eq!(whitespace.iter().map(|row| (row.0.as_str(), row.1.as_str(), row.2.as_str(), row.3.as_str())).collect::<Vec<_>>(),
        vec![
            ("peer", "peer-name", "", "conn::peer"),
            ("same:id", "first-raw", "", "conn::same:id"),
        ]);
    assert!(whitespace.iter().all(|row| row.4.is_none()));
    let exact = connections(" FIRST-RAW ");
    assert_eq!(exact.len(), 1);
    assert_eq!((exact[0].0.as_str(), exact[0].1.as_str(), exact[0].3.as_str()),
        ("same:id", "first-raw", "conn::same:id"));
    let matched = exact[0].4.as_ref().unwrap();
    assert_eq!((matched.rank, matched.reason, matched.context.as_str()),
        (0, MatchReason::Name, "first-raw"));
    assert!(connections("later-alias").is_empty());
}

#[test]
fn locator_borrows_the_active_session_catalog_and_preserves_raw_context() {
    let mut params = base_params();
    params.grouped = vec![GroupedSection {
        group: String::new(),
        connections: vec![
            ConnectionSnapshot::new("c1", "Live catalog", "mysql"),
            ConnectionSnapshot::new("foreign", "Idle peer", "mysql"),
        ],
    }];
    params.active_connections.insert("c1".into(), connected_entry("current"));
    params.schemas.insert("current".into(), SchemaStateSnapshot {
        databases: vec!["app".into()],
        schema_names: vec![" raw:schema ".into()],
        tables: vec![tbl_in("live.schema", "catalog-view", TableType::View)],
        ..Default::default()
    });
    params.schemas.insert("stale".into(), SchemaStateSnapshot {
        tables: vec![tbl("stale-schema-only", TableType::Table)],
        ..Default::default()
    });
    params.db_tables_map.insert("current::app".into(),
        vec![tbl_in(" qa.schema ", "table.dot", TableType::Table)]);
    params.db_tables_map.insert("stale::app".into(),
        vec![tbl("stale-table-only", TableType::Table)]);
    params.db_objects_map.insert("c1::app::functions".into(), vec![DatabaseObject {
        kind: "function".into(),
        schema: Some(" raw ".into()),
        name: "function.dot".into(),
        ..Default::default()
    }]);
    params.db_objects_map.insert("foreign::app::functions".into(),
        vec![obj("function", "foreign-only")]);
    let mut matches = |query: &str| {
        params.query = query.to_owned();
        rows_of(&params).into_iter().filter_map(|row| match row {
            NavigatorRow::Connection { id, match_payload, .. } => {
                let p = match_payload.expect("a non-empty normalized query must have a match");
                Some((id, p.rank, p.reason, p.context))
            }
            _ => None,
        }).collect::<Vec<_>>()
    };
    assert_eq!(matches("raw:schema"),
        vec![("c1".to_owned(), 40, MatchReason::Schema, " raw:schema ".to_owned())]);
    assert_eq!(matches("catalog-view"),
        vec![("c1".to_owned(), 50, MatchReason::View, "live.schema.catalog-view".to_owned())]);
    assert_eq!(matches("table.dot"),
        vec![("c1".to_owned(), 50, MatchReason::Table, " qa.schema .table.dot".to_owned())]);
    assert_eq!(matches("function.dot"),
        vec![("c1".to_owned(), 50, MatchReason::Object, "app. raw .function.dot".to_owned())]);
    for miss in ["stale-schema-only", "stale-table-only", "foreign-only"] {
        assert!(matches(miss).is_empty(), "{miss}");
    }
}
