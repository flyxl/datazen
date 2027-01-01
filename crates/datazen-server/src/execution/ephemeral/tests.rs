use super::*;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[test]
fn minted_handles_carry_the_ephemeral_prefix_and_unique_ids() {
    let registry = EphemeralSessions::new();
    let first = registry
        .mint("org-1", "user-1", now())
        .expect("mint under capacity");
    let second = registry
        .mint("org-1", "user-1", now())
        .expect("second mint");
    assert!(first.id.starts_with("eph-"), "{first:?}");
    assert_ne!(first.id, second.id, "CSPRNG 句柄不得重复");
}

#[test]
fn take_is_one_shot_for_the_right_owner() {
    let registry = EphemeralSessions::new();
    let handle = registry.mint("org-1", "user-1", now()).expect("mint");
    assert!(
        registry.take(&handle, "org-1", "user-1", now()).is_some(),
        "归属一致的一次消费成立"
    );
    assert!(
        registry.take(&handle, "org-1", "user-1", now()).is_none(),
        "消费即删：第二次取同一句柄必须落空"
    );
}

#[test]
fn take_refuses_a_mismatched_owner_without_destroying_the_entry() {
    let registry = EphemeralSessions::new();
    let handle = registry.mint("org-1", "user-1", now()).expect("mint");
    // 越组织冒领：拒绝，且不销毁原条目（打掉他人句柄不是能力）。
    assert!(registry.take(&handle, "org-2", "user-1", now()).is_none());
    assert!(
        registry.take(&handle, "org-1", "user-1", now()).is_some(),
        "被冒领后的原句柄仍归原主体消费"
    );
    // 越主体同理。
    let handle = registry.mint("org-1", "user-1", now()).expect("mint");
    assert!(registry.take(&handle, "org-1", "user-9", now()).is_none());
}

#[test]
fn expired_handles_stop_consuming() {
    let registry = EphemeralSessions::new();
    let handle = registry.mint("org-1", "user-1", now()).expect("mint");
    // TTL 30 分钟：把 now 拨过期限再取，必须落空（惰性 prune）。
    let after_ttl = now() + EPHEMERAL_TTL.as_secs() + 1;
    assert!(
        registry
            .take(&handle, "org-1", "user-1", after_ttl)
            .is_none(),
        "过期句柄不可消费"
    );
}

#[test]
fn mint_fails_closed_when_the_registry_is_full() {
    let registry = EphemeralSessions::new();
    let start = now();
    for index in 0..EPHEMERAL_CAPACITY {
        registry
            .mint("org-1", "user-1", start + index as u64)
            .expect("each mint under capacity");
    }
    let error = registry
        .mint("org-1", "user-1", start + EPHEMERAL_CAPACITY as u64)
        .expect_err("full registry must refuse");
    assert!(
        matches!(error, PortError::QuotaExceeded(_)),
        "表满按 QuotaExceeded 拒绝：{error}"
    );
}
