use super::*;

#[test]
fn exact_raw_rows_and_bounded_display_remain_separate() {
    assert_eq!(
        kv::scan_hash(2, " hash ", u64::MAX, " a? ")
            .unwrap()
            .into_parts()
            .1,
        json!({"dbIndex":2,"strict":true,"key":" hash ","cursor":u64::MAX,"count":16,"matchPattern":" a? "})
    );
    let long = "界".repeat(2300);
    let page = page(json!({"cursor":u64::MAX,"entries":[
        {"field":"long","value":long.clone()}, {"field":" alpha ","value":" short "}
    ]}))
    .unwrap();
    assert_eq!(page.rows[0].1, long);
    let KvCollectionPreview::Hash { rows, partial } = preview(&page) else {
        panic!()
    };
    assert!(partial);
    assert_eq!(rows[0].1.chars().count(), 129);
    assert!(rows[0].1.ends_with('…'));
    assert_eq!(rows[1], (" alpha ".into(), " short ".into()));
}

#[test]
fn empty_partial_and_malformed_are_distinct() {
    assert_eq!(
        preview(&page(json!({"cursor":1u64,"entries":[]})).unwrap()),
        KvCollectionPreview::Hash {
            rows: vec![],
            partial: true
        }
    );
    assert_eq!(
        preview(
            &page(json!({"cursor":0,"entries":vec![json!({"field":"a","value":"v"});17]}))
                .unwrap()
        ),
        KvCollectionPreview::Hash {
            rows: vec![("a".into(), "v".into()); 16],
            partial: true
        }
    );
    assert!(page(json!({"cursor":1u64,"entries":[{"field":"field","value":null}]})).is_err());
}
