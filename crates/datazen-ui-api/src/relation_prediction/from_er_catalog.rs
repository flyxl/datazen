//! Adapt verified native ER facts without changing the shared predictor.
use super::{DeclaredForeignKey, PredictionColumn, PredictionTable};
use crate::native_er_catalog::{Identity, PredictionMetadata, Reply, Request};
use std::collections::{BTreeMap, BTreeSet};

/// The owner supplies its still-current request (attachment and epoch) and
/// the exact physical namespace it resolved, not the navigator's display label.
pub fn from_verified_catalog(
    expected: &Request,
    physical_schema: Option<&str>,
    reply: &Reply,
) -> Option<Vec<PredictionTable>> {
    if &reply.request != expected {
        return None;
    }
    let tables = reply.result.as_ref().ok()?;
    let names: BTreeSet<_> = expected.tables.iter().map(String::as_str).collect();
    if names.len() != tables.len() || names.len() != expected.tables.len() {
        return None;
    }
    let mut by_name = BTreeMap::new();
    for table in tables {
        let id = &table.relation;
        if id.database != expected.database
            || id.schema.as_deref() != physical_schema
            || !names.contains(id.table.as_str())
            || by_name
                .insert(id.table.to_ascii_lowercase(), table)
                .is_some()
        {
            return None;
        }
    }
    tables
        .iter()
        .map(|table| {
            let PredictionMetadata::Complete { nullable, indexes } = &table.prediction else {
                return None;
            };
            let id = &table.relation;
            let cols = column_names(table.columns.iter().map(|c| c.name.as_str()))?;
            if nullable.len() != cols.len() {
                return None;
            }
            let keys = |names: &[String]| {
                names
                    .iter()
                    .map(|n| cols.get(&n.to_ascii_lowercase()).map(|v| (*v).to_owned()))
                    .collect::<Option<Vec<_>>>()
            };
            let valid_indexes = indexes
                .iter()
                .map(|i| {
                    if i.columns.is_empty() {
                        return None;
                    }
                    Some((i.unique, keys(&i.columns)?))
                })
                .collect::<Option<Vec<_>>>()?;
            let indexed: BTreeSet<_> = valid_indexes
                .iter()
                .flat_map(|(_, cols)| cols.iter().map(String::as_str))
                .collect();
            let columns = table
                .columns
                .iter()
                .map(|col| {
                    Some(PredictionColumn {
                        name: col.name.clone(),
                        data_type: col.sql_type.clone(),
                        nullable: *nullable.get(&col.name)?,
                        indexed: indexed.contains(col.name.as_str()),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            let primary_key = keys(&table.primary_keys)?;
            let declared_foreign_keys = table
                .foreign_keys
                .iter()
                .map(|fk| {
                    if fk.columns.is_empty()
                        || fk.columns.len() != fk.target_columns.len()
                        || fk.target.database != id.database
                        || fk.target.schema != id.schema
                    {
                        return None;
                    }
                    let target = by_name.get(&fk.target.table.to_ascii_lowercase());
                    let referenced_columns = target
                        .and_then(|t| {
                            let map = column_names(t.columns.iter().map(|c| c.name.as_str()))?;
                            if fk.target_columns.iter().all(Option::is_none) {
                                if t.primary_keys.len() != fk.columns.len() {
                                    return None;
                                }
                                return t
                                    .primary_keys
                                    .iter()
                                    .map(|n| {
                                        map.get(&n.to_ascii_lowercase()).map(|v| (*v).to_owned())
                                    })
                                    .collect();
                            }
                            fk.target_columns
                                .iter()
                                .map(|n| {
                                    map.get(&n.as_ref()?.to_ascii_lowercase())
                                        .map(|v| (*v).to_owned())
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    // Preserve declared source suppression even for unknown targets.
                    Some(DeclaredForeignKey {
                        columns: keys(&fk.columns)?,
                        referenced_table: identity(target.map_or(&fk.target, |t| &t.relation)),
                        referenced_columns,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(PredictionTable {
                id: identity(id),
                name: id.table.clone(),
                schema: Some(namespace(id)),
                columns,
                primary_key,
                unique_column_sets: valid_indexes
                    .iter()
                    .filter(|(unique, _)| *unique)
                    .map(|(_, v)| v.clone())
                    .collect(),
                declared_foreign_keys,
            })
        })
        .collect()
}

fn column_names<'a>(names: impl Iterator<Item = &'a str>) -> Option<BTreeMap<String, &'a str>> {
    let mut columns = BTreeMap::new();
    for name in names {
        if columns.insert(name.to_ascii_lowercase(), name).is_some() {
            return None;
        }
    }
    Some(columns)
}

fn namespace(value: &Identity) -> String {
    let database = &value.database;
    match &value.schema {
        Some(schema) => format!("{}:{database}+{}:{schema}", database.len(), schema.len()),
        None => format!("{}:{database}-", database.len()),
    }
}

fn identity(value: &Identity) -> String {
    format!("{}{}:{}", namespace(value), value.table.len(), value.table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_qualified_and_sqlite_case_is_ascii() {
        let id = |db: &str, schema: Option<&str>, name: &str| Identity {
            database: db.into(),
            schema: schema.map(str::to_owned),
            table: name.into(),
        };
        assert_ne!(
            identity(&id("a.b", None, "表.\"")),
            identity(&id("a", Some("b"), "表.\""))
        );
        assert_ne!(
            identity(&id("a", None, "x")),
            identity(&id("a", Some(""), "x"))
        );
        assert!(column_names(["Id", "ID"].into_iter()).is_none());
        let columns = column_names(["Ä", "ä", "Table.ID"].into_iter()).unwrap();
        assert_eq!(columns["table.id"], "Table.ID");
        assert_eq!(columns["Ä"], "Ä");
        assert_eq!(columns["ä"], "ä");
    }
    fn fixture() -> (Request, Reply) {
        use crate::native_er_catalog::{Column, ForeignKey, PredictionIndex, Table};
        use crate::native_navigator_objects::Attachment;

        let request = Request {
            attachment: Attachment {
                connection: "test".into(),
                generation: 1,
                attachment_token: "owned".into(),
                engine: "sqlite".into(),
                quote_char: '"',
                default_database: Some("main".into()),
                object_kinds: vec![],
                object_databases: vec!["main".into(), "other".into()],
                database_counts: false,
                relation_reads: true,
                batch_export: false,
                sqlite_csv_import: false,
                server_status: false,
                process_list: false,
                terminate_process: false,
                privileges: false,
                grant_options: Vec::new(),
                revoke_table_privilege: false,
                drop_privilege_role: false,
                document_reads: false,
                document_writes: false,
            },
            epoch: 7,
            database: "main".into(),
            display_schema: "visible label".into(),
            tables: vec!["Parent.Table".into(), "child".into()],
        };
        let relation = |table: &str| Identity {
            database: "main".into(),
            schema: None,
            table: table.into(),
        };
        let table = |name: &str, columns: &[&str], primary: &[&str]| Table {
            relation: relation(name),
            columns: columns
                .iter()
                .map(|n| Column {
                    name: (*n).into(),
                    sql_type: "INTEGER".into(),
                })
                .collect(),
            primary_keys: primary.iter().map(|n| (*n).into()).collect(),
            foreign_keys: vec![],
            prediction: PredictionMetadata::Complete {
                nullable: columns.iter().map(|n| ((*n).into(), false)).collect(),
                indexes: vec![],
            },
        };
        let mut parent = table("Parent.Table", &["B", "A", "U"], &["A", "B"]);
        let PredictionMetadata::Complete { indexes, .. } = &mut parent.prediction else {
            unreachable!()
        };
        indexes.push(PredictionIndex {
            name: "u".into(),
            unique: true,
            columns: vec!["U".into(), "b".into()],
        });
        let mut child = table("child", &["X", "Y", "Parent_Table_A"], &[]);
        child.foreign_keys.push(ForeignKey {
            target: relation("pArEnT.tAbLe"),
            columns: vec!["x".into(), "y".into()],
            target_columns: vec![None, None],
        });
        child.foreign_keys.push(ForeignKey {
            target: relation("omitted"),
            columns: vec!["Parent_Table_A".into()],
            target_columns: vec![Some("id".into())],
        });
        (
            request.clone(),
            Reply {
                request,
                result: Ok(vec![child, parent]),
            },
        )
    }

    #[test]
    fn verified_snapshot_preserves_order_and_all_declared_source_vetoes() {
        let (current, reply) = fixture();
        let inputs = from_verified_catalog(&current, None, &reply).unwrap();
        let [child, parent] = inputs.as_slice() else {
            panic!("expected full snapshot")
        };
        assert_eq!(parent.primary_key, ["A", "B"]);
        assert_eq!(
            parent
                .columns
                .iter()
                .map(|c| (c.name.as_str(), c.indexed))
                .collect::<Vec<_>>(),
            [("B", true), ("A", false), ("U", true)]
        );
        assert_eq!(
            parent.unique_column_sets,
            [vec!["U".to_owned(), "B".to_owned()]]
        );
        assert_eq!(child.declared_foreign_keys[0].columns, ["X", "Y"]);
        assert_eq!(child.declared_foreign_keys[0].referenced_table, parent.id);
        assert_eq!(
            child.declared_foreign_keys[0].referenced_columns,
            ["A", "B"]
        );
        assert_eq!(child.declared_foreign_keys[1].columns, ["Parent_Table_A"]);
        assert!(child.declared_foreign_keys[1].referenced_columns.is_empty());
        let candidates = super::super::predict_relations(&inputs, &Default::default());
        assert!(!candidates
            .iter()
            .any(|candidate| candidate.from_table == child.id));
    }

    #[test]
    fn rejects_stale_incomplete_missing_duplicate_or_foreign_snapshots() {
        let (current, reply) = fixture();
        let mut stale = reply.clone();
        stale.request.attachment.generation += 1;
        assert!(from_verified_catalog(&current, None, &stale).is_none());
        stale = reply.clone();
        stale.request.epoch += 1;
        assert!(from_verified_catalog(&current, None, &stale).is_none());
        assert!(from_verified_catalog(&current, Some("visible label"), &reply).is_none());
        for mutate in [
            (|r: &mut Reply| {
                r.result.as_mut().unwrap()[0].prediction = PredictionMetadata::Incomplete
            }) as fn(&mut Reply),
            |r| r.result.as_mut().unwrap()[0].prediction = PredictionMetadata::Unsupported,
            |r| {
                r.result.as_mut().unwrap().pop();
            },
            |r| {
                let rows = r.result.as_mut().unwrap();
                rows[0] = rows[1].clone();
            },
            |r| r.result.as_mut().unwrap()[0].relation.database = "other".into(),
        ] {
            let mut bad = reply.clone();
            mutate(&mut bad);
            assert!(from_verified_catalog(&current, None, &bad).is_none());
        }
    }
}
