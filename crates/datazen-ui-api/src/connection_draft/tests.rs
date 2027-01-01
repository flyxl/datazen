use super::ConnectionDraft;

#[test]
fn names_and_ids_keep_their_distinct_normalization_rules() {
    let draft = ConnectionDraft {
        name: "  DÉMO / 数据--42  ".into(),
        ..Default::default()
    };
    assert_eq!(draft.display_name(), "DÉMO / 数据--42");
    assert_eq!(
        draft.available_id(["d-mo-42", "d-mo-42-2", "d-mo-42-4"], || unreachable!()),
        "d-mo-42-3"
    );
    let empty = ConnectionDraft {
        name: "\t　".into(),
        ..Default::default()
    };
    assert_eq!(empty.display_name(), "Untitled");
    assert_eq!(empty.available_id([], || unreachable!()), "untitled");
}

#[test]
fn stores_keep_their_own_fallback_and_still_check_for_collisions() {
    let draft = ConnectionDraft {
        name: "中文演示".into(),
        ..Default::default()
    };
    assert_eq!(
        draft.available_id(["connection"], || "connection".into()),
        "connection-2"
    );
    assert_eq!(
        draft.available_id(["connection-2"], || "connection-2".into()),
        "connection-2-2"
    );
}
