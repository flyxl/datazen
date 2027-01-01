use super::*;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "datazen-rune-favorites-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_file_shape_is_the_desktops() {
    let root = temp_root("shape");
    let store = FileFavorites::open(&root).unwrap();
    let id = store
        .add("live", "top spenders", "SELECT * FROM users")
        .unwrap();

    let path = root.join(format!("{id}.sql"));
    let body = std::fs::read_to_string(&path).unwrap();
    assert!(
        body.starts_with("-- title: top spenders\n"),
        "title first: {body}"
    );
    assert!(
        body.contains("-- connectionId: live\n"),
        "connection: {body}"
    );
    assert!(
        body.lines().take(4).all(|line| line.starts_with("-- ")),
        "the metadata block is contiguous at the top: {body}"
    );
    assert!(
        body.ends_with("SELECT * FROM users\n"),
        "the statement and one trailing newline: {body}"
    );

    // The id is a 26-character Crockford ULID: file name order is
    // creation order.
    assert_eq!(id.len(), 26);
    assert!(
        id.bytes().all(|b| ALPHABET.contains(&b)),
        "Crockford base32: {id}"
    );

    // Two saves inside one millisecond mint increasing ids.
    let second = store.add("live", "another", "SELECT 1").unwrap();
    assert!(
        second > id,
        "monotonic inside a millisecond: {id} -> {second}"
    );
}

#[test]
fn list_rename_delete_round_trip_and_the_file_stays() {
    let root = temp_root("round-trip");
    let store = FileFavorites::open(&root).unwrap();
    let id = store.add("live", "first title", "SELECT 1").unwrap();
    assert_eq!(store.list().len(), 1);

    // Rename: the title moves, the file name does not.
    store.rename(&id, "renamed").unwrap();
    let path = root.join(format!("{id}.sql"));
    assert!(path.is_file(), "the id file is still there");
    assert!(
        !root.join("renamed.sql").exists(),
        "no second file appeared"
    );
    let listed = store.list();
    assert_eq!(listed[0].title, "renamed");
    assert_eq!(
        listed[0].sql, "SELECT 1\n",
        "the statement survived the rename"
    );
    assert_eq!(listed[0].id, id);

    // A fresh store over the same root reads the same favorite.
    let store = FileFavorites::open(&root).unwrap();
    assert_eq!(store.list()[0].title, "renamed");

    // Delete: the bytes move to trash, the listing stops.
    store.delete(&id).unwrap();
    assert!(store.list().is_empty());
    let trash = root.join(TRASH_DIR);
    let trashed: Vec<_> = std::fs::read_dir(&trash)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    assert_eq!(trashed.len(), 1, "the bytes survive in trash");
    let trashed_name = trashed[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        trashed_name.ends_with(&format!("__{id}.sql")),
        "the trash entry carries the id: {trashed_name}"
    );
    let bytes = std::fs::read_to_string(&trashed[0]).unwrap();
    assert!(
        bytes.contains("renamed"),
        "the trashed file keeps the content"
    );
}

#[test]
fn a_hand_written_file_loads_verbatim() {
    let root = temp_root("hand-written");
    std::fs::create_dir_all(&root).unwrap();
    // No front-matter, and a comment line where metadata could be: the
    // body is the whole file.
    std::fs::write(root.join("plain.sql"), "-- just a note\nSELECT 2\n").unwrap();
    // A title with a line break must not spill into the statement.
    let store = FileFavorites::open(&root).unwrap();
    store
        .add("live", "odd\\nnot a newline", "SELECT 3")
        .unwrap();

    let listed = store.list();
    let plain = listed
        .iter()
        .find(|f| f.id == "plain")
        .expect("plain.sql lists");
    assert_eq!(plain.sql, "-- just a note\nSELECT 2\n");
    assert_eq!(
        plain.title, "plain",
        "a file with no title derives it from the stem"
    );
    let odd = listed
        .iter()
        .find(|f| f.title == "odd\\nnot a newline")
        .expect("the escaped title lists");
    assert_eq!(odd.sql, "SELECT 3\n");
}

#[test]
fn unsafe_ids_are_refused() {
    let root = temp_root("unsafe");
    let store = FileFavorites::open(&root).unwrap();
    assert!(store.delete("../escape").is_err());
    assert!(store.rename("no such", "x").is_err());
    assert!(
        store.add("live", " ", "SELECT 1").is_err(),
        "a blank title is refused"
    );
    assert!(
        store.add("live", "t", "  ").is_err(),
        "a blank statement is refused"
    );
}
