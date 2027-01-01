use super::*;
use std::io::Cursor;

#[test]
fn metadata_probe_matches_existing_bom_crlf_and_last_field_behavior() {
    let bytes =
        "\u{feff}-- connectionId: other\r\n-- connectionId: own\r\n-- title: Test\r\nSELECT 1;";
    let mut cursor = Cursor::new(bytes.as_bytes());
    let header = read_header(&mut cursor).unwrap();
    assert_eq!(header.connection.as_deref(), Some("own"));
    assert_eq!(header.title.as_deref(), Some("Test"));
    assert_eq!(cursor.fill_buf().unwrap(), b"SELECT 1;");
}

#[test]
fn invalid_utf8_in_a_foreign_body_is_not_read_as_a_string() {
    let mut cursor = Cursor::new(&b"-- connectionId: another\n\xff\xff"[..]);
    let header = read_header(&mut cursor).unwrap();
    assert_eq!(header.connection.as_deref(), Some("another"));
    assert_eq!(cursor.fill_buf().unwrap(), b"\xff\xff");
}

#[test]
fn rejects_oversized_metadata_without_reading_the_whole_stream() {
    let mut bytes = b"-- title: ".to_vec();
    bytes.resize(META_LIMIT * 3, b'a');
    let mut cursor = Cursor::new(bytes);
    assert!(matches!(read_header(&mut cursor), Err(ReadError::Bounds)));
    assert_eq!(cursor.position(), META_LIMIT as u64 + 1);
}

#[test]
fn wire_rows_keep_the_scoped_favorite_and_opaque_identities() {
    let root = tempfile::tempdir().unwrap();
    let store = FileFavorites::open(root.path()).unwrap();
    let id = store.add("local", "Saved query", "SELECT 1").unwrap();
    store.add("other", "Other query", "SELECT 2").unwrap();
    let (root_id, rows) = store.toolbar_snapshot("local").unwrap();
    assert_eq!(rows.len(), 1);
    let expected = store.list().into_iter().find(|row| row.id == id).unwrap();
    assert_eq!(rows[0].favorite, expected);
    assert_ne!(rows[0].artifact, [0; 32]);
    assert_ne!(rows[0].version, [0; 32]);
    let (same_root, same_rows) = store.toolbar_snapshot("local").unwrap();
    assert_eq!(root_id, same_root);
    assert!(same_rows == rows);
    store.rename(&id, "Renamed query").unwrap();
    let (_, changed) = store.toolbar_snapshot("local").unwrap();
    assert_eq!(changed[0].favorite.title, "Renamed query");
    assert_eq!(changed[0].favorite.sql, rows[0].favorite.sql);
    assert_ne!(changed[0].version, rows[0].version);
    assert!(store.toolbar_snapshot("missing").unwrap().1.is_empty());
}
