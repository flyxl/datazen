use super::*;

#[test]
fn database_transfer_uses_bounded_core_options_without_destructive_consent() {
    let request = NativeDatabaseTransferOptions {
        batch_size: 13,
        stop_on_error: false,
    };
    let options = database_options(request).unwrap();
    assert_eq!(options.batch_size, 13);
    assert!(!options.stop_on_error);
    assert!(!options.confirmed_destructive);
    assert!(!options.use_target_default_collation);
    for batch_size in [0, u32::MAX] {
        assert!(database_options(NativeDatabaseTransferOptions {
            batch_size,
            ..request
        })
        .is_err());
    }
}
