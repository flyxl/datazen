//! Schema Diff state transitions and action decisions. The shared native
//! migration wizard owns the window, title bar, navigation and dialogs.

pub mod actions;
pub mod state;

pub use state::{SavedSetupState, SchemaDiffWindowState, TABLE_LIST_WIDTH, TABLE_LIST_WIDTH_KEY};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_i18n_keys_are_the_react_literals() {
        assert_eq!(actions::KEY_TABLE_REQUIRED, "schemaDiff.tableRequired");
        assert_eq!(
            actions::KEY_SELECTION_REQUIRED,
            "schemaDiff.selectionRequired"
        );
        assert_eq!(
            actions::KEY_CROSS_DIALECT_BLOCKED,
            "schemaDiff.crossDialectObjectBlocked"
        );
        assert_eq!(actions::KEY_CLIPBOARD_FAILED, "schemaDiff.clipboardFailed");
        assert_eq!(
            actions::KEY_REPREPARE_ON_STALE_PLAN,
            "migrationJob.reprepareOnStalePlan"
        );
    }

    #[test]
    fn the_endpoints_keep_selections_and_share_connection_options() {
        use crate::views::schema_diff::use_schema_diff_endpoints::{
            EndpointConnection, EndpointSide,
        };
        let mut state = SchemaDiffWindowState::default();
        state.endpoints.on_connections(vec![
            EndpointConnection {
                id: "c1".to_owned(),
                name: "A".to_owned(),
                database_type: "mysql".to_owned(),
                database: None,
                schema: None,
            },
            EndpointConnection {
                id: "c2".to_owned(),
                name: "B".to_owned(),
                database_type: "sqlite".to_owned(),
                database: None,
                schema: None,
            },
        ]);
        let _ = state.endpoints.select_side(EndpointSide::Source, "c1");
        let _ = state.endpoints.select_side(EndpointSide::Target, "c2");
        state.endpoints.select_database(EndpointSide::Source, "  ");
        state.endpoints.select_database(EndpointSide::Target, "tdb");
        state
            .endpoints
            .select_schema(EndpointSide::Source, "sschema");

        let source = state.endpoints.source();
        let target = state.endpoints.target();
        assert_eq!(source.id, "c1");
        assert_eq!(target.id, "c2");
        assert!(
            source.database.trim().is_empty(),
            "blank represents no selection"
        );
        assert_eq!(target.database, "tdb");
        assert_eq!(source.schema, "sschema");
        assert!(target.schema.is_empty());
        let options = state.endpoints.conn_options();
        assert_eq!(options.len(), 2);
        assert_eq!(options[0], ("c1".to_owned(), "A (mysql)".to_owned()));
        assert_eq!(options[1], ("c2".to_owned(), "B (sqlite)".to_owned()));
        assert!(state.endpoints.is_cross_dialect());
    }

    #[test]
    fn the_unified_catalog_preserves_identity_keys_and_load_state() {
        use crate::views::schema_diff::schema_diff_object_identity::{
            SchemaDiffObjectIdentityVm, SchemaDiffObjectKindVm,
        };
        let mut state = SchemaDiffWindowState::default();
        let begin = state.unified.begin_load();
        assert_eq!(
            state.unified.catalog_load_state(),
            crate::views::schema_diff::use_schema_diff_unified_objects::CatalogLoadState::Loading
        );
        let object = SchemaDiffObjectIdentityVm {
            kind: SchemaDiffObjectKindVm::View,
            schema: Some("s".to_owned()),
            name: "v".to_owned(),
            signature: None,
            target_schema: None,
            target_name: None,
        };
        state
            .unified
            .on_load_answer(begin, (vec![object], Vec::new()), (vec![], Vec::new()));
        assert_eq!(
            state.unified.catalog_load_state(),
            crate::views::schema_diff::use_schema_diff_unified_objects::CatalogLoadState::Completed
        );
        use crate::views::schema_diff::schema_diff_object_identity::schema_diff_object_identity_key;
        let source_keys: Vec<_> = state
            .unified
            .source_objects()
            .iter()
            .map(schema_diff_object_identity_key)
            .collect();
        let target_keys = state.unified.target_objects();
        assert_eq!(source_keys.len(), 1);
        assert!(target_keys.is_empty());
        assert!(
            source_keys[0].contains("\"view\""),
            "the key carries the kind"
        );
        assert!(source_keys[0].contains("\"v\""), "the key carries the name");
    }

    #[test]
    fn the_job_section_target_gate_reads_the_target_side() {
        let mut state = SchemaDiffWindowState::default();
        assert!(state.endpoints.target().id.is_empty());
        state.endpoints.select_side(
            crate::views::schema_diff::use_schema_diff_endpoints::EndpointSide::Target,
            "c1",
        );
        assert!(!state.endpoints.target().id.is_empty());
    }
}
