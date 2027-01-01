use super::*;
use std::fs;
#[test]
fn builds_the_exact_react_fixture_and_does_not_overwrite() {
    let folder = tempfile::tempdir().unwrap();
    let directory = folder.path().canonicalize().unwrap();
    let owner = File::open(&directory).unwrap();
    let file = initialize(&owner, &directory).unwrap();
    let before = fs::read(&file).unwrap();
    let connection = rusqlite::Connection::open_with_flags(
        &file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut query = connection
        .prepare("SELECT region, amount, quarter FROM demo_sales ORDER BY region, quarter")
        .unwrap();
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|(a, b, c)| (a.as_str(), *b, c.as_str()))
            .collect::<Vec<_>>(),
        [
            ("East", 1200.0, "Q1"),
            ("East", 950.0, "Q2"),
            ("North", 800.0, "Q1"),
            ("North", 1100.0, "Q2"),
            ("South", 650.0, "Q1"),
            ("South", 900.0, "Q2"),
            ("West", 750.0, "Q1"),
            ("West", 950.0, "Q2"),
        ]
    );
    assert_eq!(
        initialize(&owner, &directory).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(file).unwrap(), before);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
fn refuses_relative_symlink_replaced_and_preexisting_destinations() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap().join("root");
    fs::create_dir(&root).unwrap();
    let alias = folder.path().join("alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let owner = File::open(&root).unwrap();
    assert!(initialize(&owner, Path::new("root")).is_err());
    assert!(initialize(&owner, &alias).is_err());
    let target = root.join(NAME);
    std::os::unix::fs::symlink("absent", &target).unwrap();
    assert!(initialize(&owner, &root).is_err());
    assert!(target.is_symlink());
    fs::rename(&root, folder.path().join("original")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(initialize(&owner, &root).is_err());
    assert!(fs::read_dir(root).unwrap().next().is_none());
}
