use super::*;

fn column(name: &str, visible: bool) -> ColumnEvidence {
    ColumnEvidence { name: name.into(), sql_type: "int unsigned".into(), nullable: false, visible }
}

fn metadata_rows(first: bool) -> TableEvidence {
    let mut cols = BTreeMap::from([(1, column("live", true)), (2, column("a.b", true)), (3, column("old", false))]);
    if first {
        cols.insert(4, column("last", true));
    }
    let target = ErRelationIdentity { database: "other.database".into(), schema: None, table: "parent.name".into() };
    TableEvidence {
        seen: true,
        columns: cols,
        constraints: BTreeMap::from([("PRIMARY".into(), KeyKind::Primary), ("fk.name".into(), KeyKind::Foreign)]),
        keys: BTreeMap::from([
            ("PRIMARY".into(), BTreeMap::from([
                (1, KeyMember { column: "a.b".into(), target: None }),
                (2, KeyMember { column: "live".into(), target: None }),
            ])),
            ("fk.name".into(), BTreeMap::from([
                (1, KeyMember { column: "a.b".into(), target: Some((target.clone(), "parent_2".into())) }),
                (2, KeyMember { column: "old".into(), target: Some((target, "parent_1".into())) }),
            ])),
        ]),
    }
}

#[test]
fn qualified_identities_and_composite_pairs_stay_literal_and_ordered() {
    let graph = assemble("db.name", "table.name", metadata_rows(true)).unwrap();
    assert_eq!(graph.relation, ErRelationIdentity { database: "db.name".into(), schema: None, table: "table.name".into() });
    assert_eq!(graph.columns.iter().map(|v| (&*v.name, v.is_primary_key)).collect::<Vec<_>>(),
        [("live", true), ("a.b", true), ("last", false)]);
    assert_eq!(graph.primary_keys, ["a.b", "live"]);
    let [key] = graph.foreign_keys.as_slice() else { panic!("one FK") };
    assert_eq!((&*key.target.database, key.target.schema.as_deref(), &*key.target.table),
        ("other.database", None, "parent.name"));
    assert_eq!(key.columns, ["a.b", "old"]);
    assert_eq!(key.target_columns, [Some("parent_2".to_owned()), Some("parent_1".to_owned())]);
    let dotted = ["qualified.like.literal".to_owned(), "plain".to_owned()];
    assert!(requested("db.name", None, &dotted).is_ok());
    assert!(matches!(requested("db.name", Some("wrong"), &dotted), Err(DriverError::InvalidConfig(_))));
}

#[test]
fn unsupported_dictionary_and_metadata_gaps_never_become_a_diagram() {
    assert!(!supported_dictionary("10.11.8-MariaDB", "MariaDB Server"));
    assert!(!supported_dictionary("5.7.44", "MySQL Community Server (GPL)"));
    assert!(!supported_dictionary("8.0.23", "MySQL Community Server (GPL)"));
    assert!(!supported_dictionary("8.0.44-tidb", "TiDB Server"));
    assert!(supported_dictionary("8.0.46", "MySQL Community Server - GPL"));
    assert!(supported_dictionary("8.4.6", "MySQL Enterprise Server - Commercial"));
    let mut rows = metadata_rows(true);
    rows.keys.get_mut("fk.name").unwrap().remove(&1);
    assert!(assemble("db", "table", rows).is_err());
    let mut rows = metadata_rows(true);
    rows.keys.get_mut("fk.name").unwrap().get_mut(&2).unwrap().target.as_mut().unwrap().0.database = "decoy".into();
    assert!(assemble("db", "table", rows).is_err());
    let mut rows = metadata_rows(true);
    rows.columns.remove(&2);
    assert!(assemble("db", "table", rows).is_err());
    let mut rows = metadata_rows(true);
    rows.constraints.remove("fk.name");
    assert!(assemble("db", "table", rows).is_err());
    let mut rows = metadata_rows(true);
    rows.seen = false;
    assert!(assemble("db", "table", rows).is_err());
}

#[test]
fn complete_257_table_manifest_stays_in_scope_and_orders_independently_of_arrival() {
    let names: Vec<_> = (0..257).rev().map(|i| format!("table_{i:03}")).collect();
    let mut metadata = Evidence::new("db", requested("db", None, &names).unwrap());
    for owner in &names {
        metadata.add((owner.clone(), RowEvidence::Column(1, column("id", true)))).unwrap();
        metadata.add((owner.clone(), RowEvidence::Table)).unwrap();
    }
    assert!(metadata.add(("outside".into(), RowEvidence::Table)).is_err());
    let result = metadata.finish().unwrap();
    assert_eq!(result.len(), 257);
    assert_eq!(result.first().unwrap().relation.table, "table_000");
    assert_eq!(result.last().unwrap().relation.table, "table_256");
    assert!(requested("db", None, &["duplicate".into(), "duplicate".into()]).is_err());
    assert!(requested("db", None, &[]).is_err());
    let mut incomplete = Evidence::new("db", requested("db", None, &names).unwrap());
    incomplete.add((names[0].clone(), RowEvidence::Table)).unwrap();
    assert!(incomplete.finish().is_err());
}
