use std::collections::{BTreeMap, HashMap, HashSet};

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
