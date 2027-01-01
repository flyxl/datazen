use super::*;

#[test]
fn new_collection_entries_require_exact_fields_and_finite_scores() {
    for value in ["", "member", "=2", "member=nan", "member=inf"] {
        assert!(edit_args(0, "z", &KvCollectionEdit::SortedSetAdd, "", value).is_err());
    }
    let (cmd, args) = edit_args(2, "z", &KvCollectionEdit::SortedSetAdd, "", "member=1.5")
        .unwrap()
        .into_parts();
    assert_eq!(cmd, "zset_add");
    assert_eq!(args["createMemberOnly"], true);
    assert_eq!(args["dbIndex"], 2);
    assert!(edit_args(0, "h", &KvCollectionEdit::HashAdd, "", "=value").is_err());
}
