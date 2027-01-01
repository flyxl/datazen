use super::*;
use crate::store::test_support::sqlite_config;

#[test]
fn the_backend_refuses_a_replaced_review_target_until_the_review_ends() {
    let review = ProfileReview::default();
    let original = sqlite_config("reviewed", Some("original.sqlite".into()));
    let mut replacement = original.clone();
    replacement.database = Some("replacement.sqlite".into());
    let unrelated = sqlite_config("unrelated", Some("unrelated.sqlite".into()));

    let pin = review
        .pin(&original.id, fingerprint(&original).unwrap())
        .unwrap();
    assert!(review.check(&original).is_ok());
    assert!(review.check(&replacement).is_err());
    assert!(review.check(&unrelated).is_ok());
    drop(pin);
    assert!(review.check(&replacement).is_ok());
}
