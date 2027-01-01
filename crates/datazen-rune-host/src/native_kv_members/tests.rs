use super::*;
#[test]
fn request_retains_glob_and_all_cursor_bits() {
    assert_eq!(
        kv::scan_set(2, "k", u64::MAX, " [a-Z]* ")
            .unwrap()
            .into_parts()
            .1,
        json!({"dbIndex":2,"strict":true,"key":"k","count":16,"cursor":u64::MAX,"matchPattern":" [a-Z]* "})
    );
    assert!(kv::scan_set(0, "k", 0, "")
        .unwrap()
        .into_parts()
        .1
        .get("matchPattern")
        .is_none());
    assert!(kv::scan_set(0, "k", 0, &"界".repeat(171)).is_err());
}
#[test]
fn whole_batches_or_errors_only() {
    assert_eq!(
        page(KvMemberKind::Set, json!({"cursor":u64::MAX,"members":[]}))
            .unwrap()
            .cursor,
        u64::MAX
    );
    assert!(page(
        KvMemberKind::Set,
        json!({"cursor":0,"members":["good",false]})
    )
    .is_err());
    assert_eq!(
        page(
            KvMemberKind::Set,
            json!({"cursor":10,"members":vec!["x";513]})
        ),
        Err(BUDGET)
    );
    assert_eq!(
        page(
            KvMemberKind::Set,
            json!({"cursor":10,"members":["x".repeat(256*1024+1)]})
        ),
        Err(BUDGET)
    );
    let p = page(
        KvMemberKind::ZSet,
        json!({"cursor":0,"members":[{"member":"�","score":null}]}),
    )
    .unwrap();
    assert_eq!(p.rows, KvMemberRows::ZSet(vec![("�".into(), None)]));
    assert!(page(
        KvMemberKind::ZSet,
        json!({"cursor":0,"members":[{"member":"a"}]})
    )
    .is_err());
}
