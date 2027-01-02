use super::*;
use crate::DatabaseTypeMeta;

fn registry() -> DatabaseRegistry {
    let mut registry = DatabaseRegistry::default();
    registry.register_metas(vec![(
        "mysql".to_owned(),
        DatabaseTypeMeta {
            quote_char: "`".to_owned(),
            ..Default::default()
        },
    )]);
    registry
}

fn context() -> TableContext {
    TableContext {
        connection_id: "connection-1".to_owned(),
        db_session_id: "session-1".to_owned(),
        database_type: "mysql".to_owned(),
        database: "app".to_owned(),
        schema: Some("sales".to_owned()),
        table_name: "order`items".to_owned(),
    }
}

#[test]
fn identifiers_are_quoted_through_driver_metadata() {
    let context = context();
    let registry = registry();
    assert_eq!(
        quote_table_identifier(&context, &registry),
        "`sales`.`order``items`"
    );
    assert_eq!(
        build_safe_table_sql_template(&context, TableSqlActionKind::Select, &registry),
        Some("SELECT * FROM `sales`.`order``items`;".to_owned())
    );
    assert_eq!(
        build_safe_table_sql_template(&context, TableSqlActionKind::OpenData, &registry),
        None
    );
}

#[test]
fn all_safe_templates_are_draft_text_with_no_guessed_columns() {
    let context = context();
    let registry = registry();
    assert_eq!(
        build_safe_table_sql_template(&context, TableSqlActionKind::Insert, &registry),
        Some(
            "INSERT INTO `sales`.`order``items` /* driver-generated columns and values */;"
                .to_owned()
        )
    );
    assert_eq!(
        build_safe_table_sql_template(&context, TableSqlActionKind::Update, &registry),
        Some("UPDATE `sales`.`order``items` SET /* driver-generated assignments */ WHERE /* driver-generated predicate */;".to_owned())
    );
    assert_eq!(
        build_safe_table_sql_template(&context, TableSqlActionKind::Ddl, &registry),
        Some(
            "/* Driver-generated DDL for `sales`.`order``items`; use the existing DDL command. */"
                .to_owned()
        )
    );
}

#[test]
fn crate_root_reexports_the_table_sql_action_surface() {
    let context: crate::TableContext = context();
    let registry = registry();
    assert_eq!(
        crate::quote_table_identifier(&context, &registry),
        "`sales`.`order``items`"
    );
    assert_eq!(
        crate::build_safe_table_sql_template(
            &context,
            crate::TableSqlActionKind::Select,
            &registry
        ),
        Some("SELECT * FROM `sales`.`order``items`;".to_owned())
    );
}

#[test]
fn the_no_primary_key_escape_hatch_is_a_read_first_select_draft() {
    let registry = registry();
    let context = context();
    let template = crate::build_no_primary_key_edit_template(&context, &registry);
    let lines = template.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("-- This table has no primary key"));
    assert!(lines[1].starts_with("-- Select the rows first, then write the UPDATE/DELETE"));
    assert_eq!(
        lines[2],
        "SELECT * FROM `sales`.`order``items` WHERE /* e.g. id = 123 */;"
    );
    assert!(template.ends_with(';'));

    assert_ne!(
        Some(template),
        build_safe_table_sql_template(&context, TableSqlActionKind::Select, &registry)
    );
}
