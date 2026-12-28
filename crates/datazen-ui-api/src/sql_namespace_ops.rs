use std::collections::BTreeMap;

use crate::build_editor_schema::{is_leaf, overlay_column_map, SqlNamespace};

fn descend<'a>(tree: &'a SqlNamespace, segments: &[String]) -> Option<&'a SqlNamespace> {
    let mut node = tree;
    for segment in segments {
        let SqlNamespace::Branch(branch) = node else {
            return None;
        };
        node = branch.get(segment)?;
    }
    Some(node)
}

pub fn namespace_has_child(tree: &SqlNamespace, segments: &[String]) -> bool {
    descend(tree, segments).is_some()
}

pub fn namespace_child_names(tree: &SqlNamespace, segments: &[String]) -> Vec<String> {
    match descend(tree, segments) {
        Some(SqlNamespace::Branch(branch)) => branch.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

pub fn namespace_branch_child_names(tree: &SqlNamespace, segments: &[String]) -> Vec<String> {
    match descend(tree, segments) {
        Some(SqlNamespace::Branch(branch)) => branch
            .iter()
            .filter(|(_, child)| !is_leaf(child))
            .map(|(name, _)| name.clone())
            .collect(),
        _ => Vec::new(),
    }
}

pub fn overlay_column_map_owned(
    tree: &SqlNamespace,
    column_map: &BTreeMap<String, Vec<String>>,
) -> SqlNamespace {
    overlay_column_map(tree, column_map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(entries: Vec<(&str, SqlNamespace)>) -> SqlNamespace {
        SqlNamespace::Branch(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        )
    }

    fn table(columns: &[&str]) -> SqlNamespace {
        SqlNamespace::Table(columns.iter().map(|value| (*value).to_owned()).collect())
    }

    fn segs(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn equivalence_with_existing_ports() {
        assert!(!crate::is_schema_grouping_schema(None));
        assert!(!crate::is_schema_grouping_schema(Some("CATALOG")));
        assert!(!crate::is_schema_grouping_schema(Some("SCHEMA")));
        assert!(crate::is_schema_grouping_schema(Some("public")));
        assert_eq!(crate::path_key(&["a", "b"]), "a/b");
        assert!(is_leaf(&table(&["id"])));
        assert!(!is_leaf(&branch(vec![])));
        let mut map = BTreeMap::new();
        map.insert("users".to_owned(), vec!["id".to_owned()]);
        let overlaid = overlay_column_map_owned(&branch(vec![("users", table(&[]))]), &map);
        assert_eq!(overlaid, branch(vec![("users", table(&["id"]))]));
    }

    #[test]
    fn child_name_variants_and_missing_paths() {
        let tree = branch(vec![
            ("users", table(&[])),
            ("public", branch(vec![("orders", table(&[]))])),
        ]);
        assert!(namespace_has_child(&tree, &[]));
        assert!(namespace_has_child(&tree, &segs(&["public"])));
        assert!(!namespace_has_child(&tree, &segs(&["missing"])));
        assert!(
            !namespace_has_child(&tree, &segs(&["users", "x"])),
            "a table leaf has no children"
        );
        assert_eq!(namespace_child_names(&tree, &[]), vec!["public", "users"]);
        assert_eq!(namespace_branch_child_names(&tree, &[]), vec!["public"]);
        assert_eq!(
            namespace_child_names(&tree, &segs(&["users"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn crate_root_surface_is_reexported() {
        let _ = crate::merge_namespace_path;
        let _ = crate::omit_table_leaf;
        let _ = crate::namespace_tree_has_child;
        let _ = crate::namespace_child_names;
        let _ = crate::namespace_branch_child_names;
        let _ = crate::collect_table_leaf_names;
        let _ = crate::overlay_column_map_owned;
        let _: Option<crate::NamespaceMergeKind> = None;
    }
}
