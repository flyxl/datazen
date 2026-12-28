use std::collections::{BTreeMap, BTreeSet};

use crate::SqlNamespace;

use super::types::NamespaceMergeKind;

pub fn path_key(segments: &[String]) -> String {
    segments.join("/")
}

fn branch_entries(node: &SqlNamespace) -> BTreeMap<String, SqlNamespace> {
    match node {
        SqlNamespace::Branch(entries) => entries.clone(),
        SqlNamespace::Leaf => BTreeMap::new(),
    }
}

pub fn collect_table_leaf_names(tree: &SqlNamespace) -> BTreeSet<String> {
    fn walk(node: &SqlNamespace, names: &mut BTreeSet<String>) {
        if let SqlNamespace::Branch(entries) = node {
            for (name, child) in entries {
                if matches!(child, SqlNamespace::Leaf) {
                    names.insert(name.clone());
                } else {
                    walk(child, names);
                }
            }
        }
    }
    let mut names = BTreeSet::new();
    walk(tree, &mut names);
    names
}

fn set_at(
    node: BTreeMap<String, SqlNamespace>,
    segments: &[String],
    kind: NamespaceMergeKind,
    names: &[String],
    replace: bool,
) -> BTreeMap<String, SqlNamespace> {
    let mut next = node;
    if segments.is_empty() {
        if kind == NamespaceMergeKind::Tables && replace {
            next.retain(|_, child| !matches!(child, SqlNamespace::Leaf));
        }
        for name in names {
            match kind {
                NamespaceMergeKind::Tables => {
                    next.insert(name.clone(), SqlNamespace::Leaf);
                }
                NamespaceMergeKind::Branch => {
                    let needs_branch = next
                        .get(name)
                        .is_none_or(|child| matches!(child, SqlNamespace::Leaf));
                    if needs_branch {
                        next.insert(name.clone(), SqlNamespace::Branch(BTreeMap::new()));
                    }
                }
            }
        }
        return next;
    }
    let head = &segments[0];
    let child = branch_entries(next.get(head).unwrap_or(&SqlNamespace::Leaf));
    let updated = set_at(child, &segments[1..], kind, names, replace);
    next.insert(head.clone(), SqlNamespace::Branch(updated));
    next
}

pub fn merge_namespace_path(
    tree: &SqlNamespace,
    segments: &[String],
    kind: NamespaceMergeKind,
    names: &[String],
    replace: bool,
) -> SqlNamespace {
    SqlNamespace::Branch(set_at(branch_entries(tree), segments, kind, names, replace))
}

pub fn omit_table_leaf(tree: &SqlNamespace, table_name: &str) -> SqlNamespace {
    match tree {
        SqlNamespace::Leaf => SqlNamespace::Leaf,
        SqlNamespace::Branch(entries) => {
            let mut out = BTreeMap::new();
            for (name, child) in entries {
                match child {
                    SqlNamespace::Leaf => {
                        if name != table_name {
                            out.insert(name.clone(), SqlNamespace::Leaf);
                        }
                    }
                    branch => {
                        out.insert(name.clone(), omit_table_leaf(branch, table_name));
                    }
                }
            }
            SqlNamespace::Branch(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel_query_context::namespace_has_child;

    fn segs(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn merge_branch_creates_missing_nodes_and_resets_leaves() {
        let tree = SqlNamespace::branch(&[("a", SqlNamespace::Leaf)]);
        let merged = merge_namespace_path(
            &tree,
            &segs(&["a"]),
            NamespaceMergeKind::Branch,
            &segs(&["b"]),
            false,
        );
        assert_eq!(
            merged,
            SqlNamespace::branch(&[(
                "a",
                SqlNamespace::branch(&[("b", SqlNamespace::branch(&[]))])
            )])
        );
        let merged =
            merge_namespace_path(&tree, &[], NamespaceMergeKind::Branch, &segs(&["a"]), false);
        assert_eq!(
            merged,
            SqlNamespace::branch(&[("a", SqlNamespace::branch(&[]))]),
            "an existing leaf is reset for branch merges"
        );
    }

    #[test]
    fn merge_tables_preserves_leaves_and_replace_clears_them() {
        let tree = SqlNamespace::branch(&[
            ("users", SqlNamespace::Leaf),
            (
                "nested",
                SqlNamespace::branch(&[("inner", SqlNamespace::Leaf)]),
            ),
        ]);
        let merged = merge_namespace_path(
            &tree,
            &[],
            NamespaceMergeKind::Tables,
            &segs(&["orders"]),
            false,
        );
        assert_eq!(
            collect_table_leaf_names(&merged),
            BTreeSet::from(["inner", "orders", "users"].map(String::from))
        );

        let replaced = merge_namespace_path(
            &tree,
            &[],
            NamespaceMergeKind::Tables,
            &segs(&["orders"]),
            true,
        );
        assert_eq!(
            collect_table_leaf_names(&replaced),
            BTreeSet::from(["inner", "orders"].map(String::from))
        );
        assert!(
            namespace_has_child(&replaced, &segs(&["nested", "inner"])),
            "catalog branches survive replace"
        );
    }

    #[test]
    fn nested_merge_discards_a_table_leaf_on_the_path() {
        let tree = SqlNamespace::branch(&[("db", SqlNamespace::Leaf)]);
        let merged = merge_namespace_path(
            &tree,
            &segs(&["db", "public"]),
            NamespaceMergeKind::Tables,
            &segs(&["users"]),
            false,
        );
        assert_eq!(
            merged,
            SqlNamespace::branch(&[(
                "db",
                SqlNamespace::branch(&[(
                    "public",
                    SqlNamespace::branch(&[("users", SqlNamespace::Leaf)])
                )])
            )])
        );
    }

    #[test]
    fn omit_removes_table_leaves_at_any_depth() {
        let tree = SqlNamespace::branch(&[
            ("users", SqlNamespace::Leaf),
            (
                "db",
                SqlNamespace::branch(&[
                    ("users", SqlNamespace::Leaf),
                    ("orders", SqlNamespace::Leaf),
                ]),
            ),
        ]);
        let omitted = omit_table_leaf(&tree, "users");
        assert_eq!(
            collect_table_leaf_names(&omitted),
            BTreeSet::from(["orders"].map(String::from))
        );
        assert!(namespace_has_child(&omitted, &segs(&["db"])));
    }
}
