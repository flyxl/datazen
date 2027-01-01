use super::*;
use crate::storage::AdminStore;

/// 单调只增：无行读出 1，bump 序列 2 → 3 → …，跨组织互不干扰。
#[test]
fn versions_are_monotonic_per_organization() {
    let store = AdminStore::open_in_memory().expect("store");
    store.migrate().expect("migrate");

    // 事务（与其连接互斥锁）在同一作用域内存活，commit 前外部不可见。
    let mut conn = store.lock_for_adapter().expect("lock");
    let tx = conn.transaction().expect("transaction");
    assert_eq!(current_tx(&tx, "org-a").expect("read"), 1, "无行时为初始 1");
    assert_eq!(
        bump_tx(&tx, "org-a", "2026-01-01T00:00:00.000Z").expect("bump"),
        2
    );
    assert_eq!(
        bump_tx(&tx, "org-a", "2026-01-01T00:01:00.000Z").expect("bump"),
        3
    );
    assert_eq!(current_tx(&tx, "org-a").expect("read"), 3);
    // 跨组织互不干扰（每组织一行）。
    assert_eq!(
        bump_tx(&tx, "org-b", "2026-01-01T00:02:00.000Z").expect("bump"),
        2
    );
    assert_eq!(current_tx(&tx, "org-b").expect("read"), 2);
    assert_eq!(current_tx(&tx, "org-a").expect("read"), 3);
    tx.commit().expect("commit");
}
