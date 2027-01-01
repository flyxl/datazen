use super::*;

#[test]
fn refuse_message_is_stable_and_detectable() {
    let err = refuse_overwrite_copy();
    let msg = err.to_string();
    assert!(is_overwrite_copy_retired_message(&msg));
    assert!(msg.contains("Transfer"));
    assert!(msg.contains("Diff Sync"));
    assert_eq!(msg, OVERWRITE_COPY_RETIRED);
}
