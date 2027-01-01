use super::*;

#[test]
fn exact_one_shot_and_explicit_forget() {
    let store = Receipts::default();
    let another_backend = Receipts::default();
    let exact = ExecutionId::new("execution-A");
    let foreign = ExecutionId::new("execution-B");
    let now = Instant::now();
    store.record_at(&exact, now);
    store.record_at(&foreign, now);
    assert!(!another_backend.take_at(&exact, now));
    assert!(!store.take_at(&ExecutionId::new("execution-a"), now));
    assert!(store.take_at(&exact, now));
    assert!(!store.take_at(&exact, now));
    store.forget(&foreign);
    assert!(!store.take_at(&foreign, now));
}

#[test]
fn duplicates_do_not_extend_ttl_and_expiry_is_inclusive() {
    let store = Receipts::default();
    let id = ExecutionId::new("one");
    let now = Instant::now();
    store.record_at(&id, now);
    store.record_at(&id, now + TTL / 2);
    assert!(!store.take_at(&id, now + TTL));
    store.record_at(&id, now + TTL);
    assert!(store.take_at(&id, now + TTL + TTL / 2));
}

#[test]
fn cap_preserves_existing_facts_and_bad_ids_are_not_stored() {
    let store = Receipts::default();
    let now = Instant::now();
    let empty = ExecutionId::new("");
    let oversized = ExecutionId::new("x".repeat(MAX_ID_BYTES + 1));
    store.record_at(&empty, now);
    store.record_at(&oversized, now);
    for i in 0..CAP {
        store.record_at(&ExecutionId::new(format!("execution-{i}")), now);
    }
    let extra = ExecutionId::new("extra");
    store.record_at(&extra, now);
    assert!(!store.take_at(&empty, now));
    assert!(!store.take_at(&oversized, now));
    assert!(!store.take_at(&extra, now));
    assert!(store.take_at(&ExecutionId::new("execution-0"), now));
    store.record_at(&extra, now);
    assert!(store.take_at(&extra, now));
}
