use super::save_workflow_rows;
use serde_json::json;

#[test]
fn loaded_workflow_csv_preserves_unicode_null_and_empty_without_clobbering() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("workflow_result.csv");
    let columns = ["名称".to_owned(), "null".to_owned(), "empty".to_owned()];
    let rows = vec![vec![json!("a,测"), json!(null), json!("")]];
    save_workflow_rows(&columns, rows.clone(), &file).unwrap();
    let original = "名称,null,empty\n\"a,测\",,\"\"\n";
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    assert!(save_workflow_rows(&columns, rows, &file).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
    let rejected = root.path().join("wrong.csv");
    assert!(save_workflow_rows(&columns, vec![vec![json!("ragged")]], &rejected).is_err());
    assert!(!rejected.exists());
}
