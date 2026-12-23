use std::collections::{BTreeMap, HashMap, HashSet};

/// React collapses a single schema level when its name is the database name.
pub(super) fn collapse_single_database_schema<T>(
    groups: Option<BTreeMap<String, T>>,
    database_name: &str,
) -> Option<BTreeMap<String, T>> {
    let collapse = groups
        .as_ref()
        .is_some_and(|groups| groups.len() == 1 && groups.contains_key(database_name));
    if collapse {
        None
    } else {
        groups
    }
}

/// React `isDatabaseOpen` — open means the user expanded it in the tree, or
/// the driver still holds a per-database resource a "close database
/// connection" could release (PostgreSQL caches one pool per foreign
/// database). Deliberately does NOT consult the effective expand state: a
/// global object search force-expands matching databases, which must not
/// read as "open".
pub(super) fn is_database_open(
    expanded_dbs: &HashSet<String>,
    open_dbs: &HashMap<String, HashSet<String>>,
    db_session_id: &str,
    db_name: &str,
    conn_id: &str,
) -> bool {
    if expanded_dbs.contains(&format!("{conn_id}::{db_name}")) {
        return true;
    }
    open_dbs
        .get(db_session_id)
        .is_some_and(|set| set.contains(db_name))
}

/// Count (or pass through) the table items a query keeps.
pub(super) fn items_matching(
    items: &[super::inputs::TableInfo],
    query_lower: &str,
) -> Vec<super::inputs::TableInfo> {
    if query_lower.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| item.name.to_lowercase().contains(query_lower))
        .cloned()
        .collect()
}

pub(super) fn objects_matching(
    objects: &[super::inputs::DatabaseObject],
    query_lower: &str,
) -> Vec<super::inputs::DatabaseObject> {
    if query_lower.is_empty() {
        return objects.to_vec();
    }
    objects
        .iter()
        .filter(|object| object.name.to_lowercase().contains(query_lower))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::collapse_single_database_schema;

    #[test]
    fn collapses_only_the_single_schema_named_after_its_database() {
        assert!(collapse_single_database_schema(
            Some(BTreeMap::from([("main".into(), 1)])),
            "main"
        )
        .is_none());
        assert_eq!(
            collapse_single_database_schema(Some(BTreeMap::from([("public".into(), 1)])), "main"),
            Some(BTreeMap::from([("public".into(), 1)])),
        );
        assert_eq!(
            collapse_single_database_schema(
                Some(BTreeMap::from([("main".into(), 1), ("aux".into(), 2)])),
                "main",
            ),
            Some(BTreeMap::from([("main".into(), 1), ("aux".into(), 2)])),
        );
    }
}
