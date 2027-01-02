use super::*;

#[test]
fn table_sql_action_kinds_keep_the_react_literals() {
    assert_eq!(TableSqlActionKind::OpenData.as_str(), "openData");
    assert_eq!(TableSqlActionKind::Select.as_str(), "select");
    assert_eq!(TableSqlActionKind::Insert.as_str(), "insert");
    assert_eq!(TableSqlActionKind::Update.as_str(), "update");
    assert_eq!(TableSqlActionKind::Ddl.as_str(), "ddl");
}

#[test]
fn object_kinds_keep_the_react_literals() {
    assert_eq!(ObjectKind::Function.as_str(), "function");
    assert_eq!(ObjectKind::Procedure.as_str(), "procedure");
    assert_eq!(ObjectKind::Trigger.as_str(), "trigger");
    assert_eq!(ObjectKind::Sequence.as_str(), "sequence");
    assert_eq!(ObjectKind::Type.as_str(), "type");
}
