use super::*;

#[test]
fn helpers_and_display() {
    assert_eq!(DataSyncError::validation("bad").to_string(), "bad");
    assert_eq!(DataSyncError::conflict("changed").to_string(), "changed");
    assert_eq!(DataSyncError::incompatible("no pk").to_string(), "no pk");
    assert_eq!(DataSyncError::cancelled("user").to_string(), "user");
    assert_eq!(
        DataSyncError::statement_failed("rejected").to_string(),
        "rejected"
    );
    assert_eq!(
        DataSyncError::not_started("preflight").to_string(),
        "preflight"
    );
    assert_eq!(
        DataSyncError::outcome_unknown("lost commit").to_string(),
        "lost commit"
    );
    let t = DataSyncError::IllegalTransition {
        from: "comparing".into(),
        to: "executing".into(),
    };
    assert!(t.to_string().contains("comparing"));
    assert!(t.to_string().contains("executing"));
}

#[test]
fn clones_and_eq() {
    let a = DataSyncError::validation("x");
    let b = a.clone();
    assert_eq!(a, b);
}
