use super::*;
use datazen_ui_api::native_transfer_scope::Recordset;

#[test]
fn typed_transfer_recordset_roundtrip_keeps_both_profile_wires() {
    for text in [
        r#"{"orderBy":"id","start":{"value":9007199254740993},"limit":18446744073709551615}"#,
        r#"{"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":false}}}"#,
    ] {
        let selection = SourceSelection {
            recordset: Some(serde_json::from_str::<Recordset>(text).unwrap()),
            ..Default::default()
        };
        let mut mapping = TableMapping::auto("records");
        apply(&mut mapping, &selection).unwrap();
        assert_eq!(
            mapping.recordset,
            selection.recordset.clone().map(|r| r.with_wire::<false>())
        );
        assert_eq!(read(&mapping).unwrap(), selection);
        apply(&mut mapping, &SourceSelection::default()).unwrap();
        assert!(mapping.recordset.is_none());
    }
}
