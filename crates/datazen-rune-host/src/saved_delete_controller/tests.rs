use super::*;
use crate::store::test_support::sqlite_config;

#[test]
fn matching_explicit_owner_is_consumed_and_stale_or_active_cannot_delete() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let config = sqlite_config("target", None);
    let name = config.name.clone();
    let original = serde_json::to_vec(&serde_json::json!({"connections": [config]})).unwrap();
    std::fs::write(&path, &original).unwrap();
    let mut controller =
        SavedDeleteController::new(Arc::new(FileConnectionRepository::open(&path).unwrap()));
    let first = DeleteOwner::next(1).unwrap();
    let second = DeleteOwner::next(2).unwrap();
    let third = DeleteOwner::next(1).unwrap();
    let prompt = controller.prepare(first, "target", &name).unwrap();
    assert!(prompt.owner == first && prompt.id == "target" && prompt.name == name);
    assert_eq!(
        controller
            .confirm(second, "target", |_| panic!("wrong owner"))
            .unwrap(),
        SavedDeleteOutcome::Stale
    );
    assert_eq!(
        controller
            .confirm(first, "other", |_| panic!("wrong target"))
            .unwrap(),
        SavedDeleteOutcome::Stale
    );
    controller.cancel(first);
    assert!(controller.prepare(first, "target", &name).is_err());
    assert_eq!(
        controller
            .confirm(first, "target", |_| panic!("cancelled"))
            .unwrap(),
        SavedDeleteOutcome::Stale
    );
    controller.prepare(second, "target", &name).unwrap();
    assert!(controller.confirm(second, "target", |_| false).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    controller.prepare(third, "target", &name).unwrap();
    assert_eq!(
        controller
            .confirm(third, "target", |id| id == "target")
            .unwrap(),
        SavedDeleteOutcome::Removed
    );
    assert_eq!(
        controller
            .confirm(third, "target", |_| panic!("consumed"))
            .unwrap(),
        SavedDeleteOutcome::Stale
    );
}
