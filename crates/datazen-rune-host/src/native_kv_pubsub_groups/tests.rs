use super::*;

#[test]
fn closed_incarnation_cannot_be_revived_and_other_db_stays_open() {
    let mut groups = Groups::default();
    let pane = groups.admit(0, 1, false).unwrap();
    pane.groups.push(Group {
        row: KvPubSubGroup {
            id: 1,
            channels: vec!["fixture".into()],
            patterns: Vec::new(),
        },
        driver_id: "fixture-subscription".into(),
    });
    groups.admit(2, 2, false).unwrap();
    let pane = groups.admit(0, 1, true).unwrap();
    assert!(pane.closed);
    assert_eq!(pane.groups.len(), 1);
    assert!(groups.admit(0, 1, false).is_err());
    assert!(groups.admit(0, 3, false).is_err());
    assert!(!groups.admit(2, 2, false).unwrap().closed);
    groups.admit(0, 1, true).unwrap().groups.clear();
    assert!(!groups.admit(0, 3, false).unwrap().closed);
    assert!(groups.admit(0, 1, true).is_err());
}
