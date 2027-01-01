use super::*;

#[test]
fn duplicate_descriptor_does_not_extend_the_transaction() {
    let root = tempfile::tempdir().unwrap();
    let dir = File::open(root.path()).unwrap();
    let name = Path::new("query-history.json");
    let writer = lock(&dir, name).unwrap();
    let duplicate = writer.0.try_clone().unwrap();
    assert!(matches!(lock(&dir, name), Err(e) if e.message == BUSY));

    drop(writer);
    let next = lock(&dir, name).unwrap();
    drop(duplicate);
    assert!(matches!(lock(&dir, name), Err(e) if e.message == BUSY));
    drop(next);
    assert!(lock(&dir, name).is_ok());
}
