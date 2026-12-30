//! Schema context actions shared by file database and live SQL navigator rows.

use super::{batch, branch_is_collapsed, database_node, database_owner, Authority, Target};
use crate::state_def::AppState;
use datazen_ui_api::native_navigator_objects::Attachment;
use rune::El;

pub(crate) fn live_schema_attachment(
    state: &AppState,
    database: &str,
    schema: &str,
) -> Option<Attachment> {
    if super::catalog_write_blocked(state) {
        return None;
    }
    let (attachment, _, node) = super::live_catalog(state, database)?;
    has_one_schema(node, schema).then(|| attachment.clone())
}

fn has_one_schema(node: &datazen_ui_api::DatabaseNode, schema: &str) -> bool {
    node.schemas
        .iter()
        .filter(|entry| entry.name == schema)
        .count()
        == 1
}

pub(super) fn owner(state: &AppState, database: &str, schema: &str) -> Option<Authority> {
    if schema.trim().is_empty()
        || super::super::saved_object_filter::projection(state)
            .is_some_and(|prefs| !datazen_ui_api::should_show_schema(schema, prefs))
    {
        return None;
    }
    if let Some(attachment) = live_schema_attachment(state, database, schema) {
        if branch_is_collapsed(state, &format!("{}::{database}", attachment.connection), "") {
            return None;
        }
        return Some(Authority::Live(attachment.attachment_token));
    }
    let owner = database_owner(state, database)?;
    if branch_is_collapsed(state, &format!("{}::{database}", owner.connection_id), "") {
        return None;
    }
    has_one_schema(database_node(state, database)?, schema).then_some(Authority::File(owner))
}

pub(crate) fn bind_schema(
    state: &AppState,
    database: &str,
    schema: &str,
    row: El,
    opener: &str,
) -> El {
    let Some(expected_owner) = owner(state, database, schema) else {
        return batch::bind(
            state,
            row,
            super::BatchScope {
                database: database.to_owned(),
                schema: Some(schema.to_owned()),
                table: None,
            },
            opener,
        );
    };
    Target::Schema {
        database: database.to_owned(),
        schema: schema.to_owned(),
    }
    .bind(row, expected_owner, opener)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{Catalog, DatabaseNode, SchemaNode};

    #[test]
    fn namespace_actions_require_one_exact_database_and_schema() {
        let mut state = AppState::default();
        let mut database = DatabaseNode {
            name: "shop".into(),
            schemas: vec![SchemaNode {
                name: "sales".into(),
                tables: vec![],
                views: vec![],
            }],
        };
        state.desktop_catalog = Some(Catalog {
            databases: vec![database.clone()],
        });
        assert_eq!(database_node(&state, "shop"), Some(&database));
        assert!(database_node(&state, "Shop").is_none());
        assert!(has_one_schema(&database, "sales"));
        assert!(!has_one_schema(&database, "Sales"));
        database.schemas.push(database.schemas[0].clone());
        assert!(!has_one_schema(&database, "sales"));
        state.desktop_catalog = Some(Catalog {
            databases: vec![database.clone(), database],
        });
        assert!(database_node(&state, "shop").is_none());
    }
}
