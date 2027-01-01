use super::*;

#[test]
fn only_explicit_success_is_accepted() {
    assert_eq!(response(0), Outcome::Accepted);
    assert_eq!(response(1), Outcome::Cancelled);
    for status in [2, 3, u32::MAX] {
        assert_eq!(response(status), Outcome::Failed);
    }
}
