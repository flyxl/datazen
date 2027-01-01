use super::*;

#[test]
fn body_limit_is_the_documented_first_version_value() {
    assert_eq!(MAX_BODY_BYTES, 8 * 1024 * 1024);
}
