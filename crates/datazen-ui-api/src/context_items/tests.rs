use super::*;

fn item(kind: ContextKind, id: &str, path: Option<&str>) -> ContextItem {
    ContextItem {
        kind,
        id: id.into(),
        name: id.into(),
        path: path.map(str::to_owned),
        database: None,
    }
}

#[test]
fn splits_tables_and_files() {
    // The React test: one table, one file with a path.
    let r = split_context_items(&[
        item(ContextKind::Table, "users", None),
        item(ContextKind::File, "a.sql", Some("a.sql")),
    ]);
    assert_eq!(r.context_tables, vec!["users".to_owned()]);
    assert_eq!(r.context_files, vec!["a.sql".to_owned()]);
}

#[test]
fn an_entry_without_a_path_falls_back_to_its_id() {
    let r = split_context_items(&[
        item(ContextKind::Dir, "/tmp/project", None),
        item(ContextKind::File, "file:1", Some("b.sql")),
    ]);
    // A directory with no path and a file whose path beats its id.
    assert_eq!(
        r.context_files,
        vec!["/tmp/project".to_owned(), "b.sql".to_owned()]
    );
    assert!(r.context_tables.is_empty());
}

#[test]
fn interleaved_input_keeps_each_list_in_input_order() {
    let r = split_context_items(&[
        item(ContextKind::File, "one.sql", Some("one.sql")),
        item(ContextKind::Table, "t1", None),
        item(ContextKind::Dir, "d", None),
        item(ContextKind::Table, "t2", None),
    ]);
    assert_eq!(r.context_files, vec!["one.sql".to_owned(), "d".to_owned()]);
    assert_eq!(r.context_tables, vec!["t1".to_owned(), "t2".to_owned()]);
}

#[test]
fn no_items_split_into_nothing() {
    let r = split_context_items(&[]);
    assert_eq!(
        r,
        SplitContextItems {
            context_files: Vec::new(),
            context_tables: Vec::new()
        }
    );
}
