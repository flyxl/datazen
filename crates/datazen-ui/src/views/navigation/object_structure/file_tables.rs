//! File tabs carry bare names. A table is safe only if its name occurs once
//! across all relations, including views and other databases.
use crate::AppState;
use datazen_ui_api::{Catalog, NativeStructureTarget};
use std::collections::HashMap;

fn relations<'a>(catalog: &'a Catalog, database: &'a str) -> impl Iterator<Item = (&'a str, bool)> {
    catalog.databases.iter().flat_map(move |db| {
        db.schemas.iter().flat_map(move |schema| {
            let local = db.name == database && schema.name == database;
            schema
                .tables
                .iter()
                .map(move |name| (name.as_str(), local))
                .chain(schema.views.iter().map(|name| (name.as_str(), false)))
        })
    })
}

fn valid(name: &str) -> bool {
    !name.is_empty() && name.trim() == name
}

fn matches_table(catalog: &Catalog, database: &str, table: &str) -> bool {
    let mut matches = relations(catalog, database).filter(|(name, _)| *name == table);
    !database.is_empty()
        && valid(table)
        && matches.next().is_some_and(|(_, local)| local)
        && matches.next().is_none()
}

/// Tree actions carry an explicit namespace. Import from a bare grid tab
/// uses the driver's implicit namespace and always revalidates the session.
pub(crate) fn file_table_target(
    state: &AppState,
    table: &str,
    namespace: Option<(&str, &str)>,
) -> Option<NativeStructureTarget> {
    let file = state.active_file_catalog()?;
    let (database, schema) = namespace.unwrap_or((file.name, file.name));
    if database != schema || !matches_table(state.desktop_catalog.as_ref()?, database, table) {
        return None;
    }
    Some(NativeStructureTarget {
        connection: state.desktop_connection.clone()?,
        session: state.navigator_value_search_session_generation?,
        database: database.into(),
        schema: schema.into(),
        table: table.into(),
    })
}

/// Collect candidates in driver order. Later collisions revoke earlier names.
pub(crate) fn file_table_names<'a>(
    catalog: &'a Catalog,
    database: &'a str,
) -> impl Iterator<Item = &'a str> {
    let mut unique = HashMap::new();
    let mut candidates = Vec::new();
    for (name, local) in relations(catalog, database) {
        let eligible = local && !database.is_empty() && valid(name);
        if unique.insert(name, eligible).is_some() {
            unique.insert(name, false);
        } else if eligible {
            candidates.push(name);
        }
    }
    candidates.into_iter().filter(move |name| unique[name])
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{DatabaseNode, SchemaNode};

    #[test]
    fn bare_table_choices_and_clicks_agree_across_catalog_collisions() {
        let schema = |name: &str, tables: &[&str], views: &[&str]| SchemaNode {
            name: name.into(),
            tables: tables.iter().map(|s| s.to_string()).collect(),
            views: views.iter().map(|s| s.to_string()).collect(),
        };
        let catalog = Catalog {
            databases: vec![
                DatabaseNode {
                    name: "active".into(),
                    schemas: vec![
                        schema(
                            "active",
                            &[
                                "z", "dupe", "dupe", "dupe", "a", "", " b", "c ", "附表", "view",
                                "other", "hidden", "remote",
                            ],
                            &["view"],
                        ),
                        schema("other", &["other"], &["hidden"]),
                    ],
                },
                DatabaseNode {
                    name: "peer".into(),
                    schemas: vec![schema("peer", &["remote"], &["v"])],
                },
            ],
        };
        let names = file_table_names(&catalog, "active").collect::<Vec<_>>();
        assert_eq!(names, ["z", "a", "附表"]);
        for (name, _) in relations(&catalog, "active") {
            assert_eq!(
                matches_table(&catalog, "active", name),
                names.contains(&name)
            );
        }
        assert!(!matches_table(&catalog, "active", "absent"));
        assert_eq!(file_table_names(&catalog, "").count(), 0);
        assert_eq!(file_table_names(&catalog, "peer").count(), 0);
    }
}
