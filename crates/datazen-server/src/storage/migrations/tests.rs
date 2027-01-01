use super::*;

#[test]
fn versions_are_ascending_without_gaps() {
    for (index, migration) in MIGRATIONS.iter().enumerate() {
        assert_eq!(
            migration.version,
            (index as i64) + 1,
            "migration versions must be 1..=n without gaps"
        );
        assert!(!migration.name.is_empty());
        assert!(!migration.expand.trim().is_empty());
    }
}
